//! Saved playlists contain a content fingerprint and offset only. Reordering
//! identical cards is safe. Editing or removing the content breaks the link
//! until the operator chooses a card again.
use super::{Entry, Panel};
use eframe::egui;
use orange_program::scene::{
    card::Spec,
    playlist::{MAX_CARD_DELAY, delay_fits},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Link {
    #[serde(with = "hex")]
    pub digest: [u8; 32],
    pub delay_seconds: u16,
}

pub(crate) mod hex {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(digest: &[u8; 32], serializer: S) -> Result<S::Ok, S::Error> {
        let mut s = String::with_capacity(64);
        for byte in digest {
            use std::fmt::Write;
            write!(s, "{byte:02x}").unwrap();
        }
        serializer.serialize_str(&s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 32], D::Error> {
        let s = String::deserialize(d)?;
        if s.len() != 64
            || !s
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(serde::de::Error::custom("invalid card fingerprint"));
        }
        let mut digest = [0; 32];
        for (i, byte) in digest.iter_mut().enumerate() {
            *byte =
                u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(serde::de::Error::custom)?;
        }
        Ok(digest)
    }
}
pub(super) fn digest(spec: &Spec) -> [u8; 32] {
    Sha256::digest(serde_json::to_vec(spec).expect("plain card fields")).into()
}

#[derive(Default)]
pub(crate) struct Library {
    rows: Vec<([u8; 32], Spec)>,
}
pub(crate) fn name(i: usize, card: &Spec) -> String {
    let display = if card.title.trim().is_empty() {
        &card.text
    } else {
        &card.title
    };
    format!(
        "{}. {} · {} 秒{}",
        i + 1,
        display.chars().take(16).collect::<String>(),
        card.seconds,
        card.motion_label()
    )
}
impl Library {
    pub fn update(&mut self, cards: &[Spec]) {
        if !self.rows.iter().map(|(_, c)| c).eq(cards) {
            self.rows = cards.iter().map(|c| (digest(c), c.clone())).collect();
        }
    }
    pub(crate) fn rows(&self) -> &[([u8; 32], Spec)] {
        &self.rows
    }
    pub(crate) fn find(&self, key: [u8; 32]) -> Option<(usize, &Spec)> {
        self.rows
            .iter()
            .enumerate()
            .find_map(|(i, (d, c))| (*d == key).then_some((i, c)))
    }
    pub(super) fn get(&self, link: Link) -> Option<(usize, &Spec)> {
        self.find(link.digest)
    }
    pub(super) fn row(&self, ui: &mut egui::Ui, entry: &mut Entry, last: bool) {
        if self.rows.is_empty() && entry.cue.is_none() {
            return;
        }
        let label = match entry.cue {
            None => "不显示".to_owned(),
            Some(link) => self
                .get(link)
                .map_or_else(|| "需重选信息卡".to_owned(), |(i, c)| name(i, c)),
        };
        ui.horizontal_wrapped(|ui| {
            ui.label("随场信息卡");
            egui::ComboBox::from_id_salt("scene-card")
                .selected_text(label)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut entry.cue, None, "不显示");
                    for (i, (id, card)) in self.rows.iter().enumerate() {
                        let active = entry.cue.is_some_and(|c| c.digest == *id);
                        if ui
                            .selectable_label(active, name(i, card))
                            .on_hover_text(&card.text)
                            .clicked()
                        {
                            entry.cue = Some(Link {
                                digest: *id,
                                delay_seconds: entry.cue.map_or(0, |c| c.delay_seconds),
                            });
                        }
                    }
                });
            if let Some(link) = &mut entry.cue {
                ui.label("切入后");
                ui.add(
                    egui::DragValue::new(&mut link.delay_seconds)
                        .range(0..=MAX_CARD_DELAY)
                        .suffix(" 秒显示"),
                );
            }
        });
        if let Some(link) = entry.cue {
            if let Some((_, card)) = self.get(link) {
                ui.weak(&card.text);
            } else {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "原卡片已修改或缺失，请保存匹配的卡组、重选或取消关联。",
                );
            }
            if !delay_fits(link.delay_seconds, entry.hold, entry.transition, last) {
                ui.colored_label(ui.visuals().warn_fg_color, "延时必须短于本项的停留时间。");
            }
        }
    }
    pub(super) fn review(&self, ui: &mut egui::Ui, entry: Entry) {
        if let Some(link) = entry.cue
            && let Some((_, c)) = self.get(link)
        {
            let position = match c.position {
                orange_program::scene::card::Position::Upper => "上方",
                _ => "下方",
            };
            ui.label(format!(
                "切入后 {} 秒 · {position} · 设定 {} 秒{}",
                link.delay_seconds,
                c.seconds,
                c.motion_label()
            ));
            if !c.title.is_empty() {
                ui.strong(&c.title);
            }
            ui.label(&c.text);
        }
    }
}
impl Panel {
    pub(super) fn confirm_cards(&mut self, ui: &mut egui::Ui, snapshot: &Value) -> bool {
        if !self.has_links() {
            return true;
        }
        ui.weak("切换完成后按节目时间显示。下一次切场时撤下，独立信息卡和卡组优先。");
        if snapshot["card"]["room_lease"] != true {
            ui.weak("转入后台后不再显示本轮播的随场卡。");
        }
        if snapshot["card"]["id"].is_string() {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "当前独立信息卡或卡组将优先显示。",
            );
        }
        ui.checkbox(
            &mut self.text_confirmed,
            "已核对全部随场卡片，同意在所有输出中显示",
        );
        self.text_confirmed
    }

    pub(super) fn has_links(&self) -> bool {
        self.entries.iter().any(|item| item.cue.is_some())
    }
    pub(super) fn check_links(&self) -> Result<(), &'static str> {
        for (i, item) in self.entries.iter().enumerate() {
            if let Some(cue) = item.cue {
                if self.cards.get(cue).is_none() {
                    return Err("随场信息卡缺失或已更改，请重新选择");
                }
                if !delay_fits(
                    cue.delay_seconds,
                    item.hold,
                    item.transition,
                    self.rounds == 1 && i + 1 == self.entries.len(),
                ) {
                    return Err("信息卡延时需短于本项停留时间");
                }
            }
        }
        Ok(())
    }
    pub(super) fn attach(&self, s: &Value, payload: &mut Value) -> Result<(), &'static str> {
        if !self.has_links() {
            return Ok(());
        }
        self.check_links()?;
        let sync = &s["scene"]["card_sync"];
        if sync["version"] != 1 || !s["card"]["revision"].is_u64() {
            return Err("本场媒体进程不支持随场信息卡");
        }
        let epoch = sync["epoch"].as_u64().ok_or("请等待本场状态刷新")?;
        let mut frozen = Vec::<&Spec>::new();
        for (i, entry) in self.entries.iter().enumerate() {
            let Some(link) = entry.cue else { continue };
            let (_, card) = self.cards.get(link).ok_or("请重新核对信息卡")?;
            if card.scroll.is_some() && s["card"]["deck_tickers"] != true {
                return Err("请使用支持卡组滚动字幕条的媒体进程");
            }
            let index = match frozen.iter().position(|c| *c == card) {
                Some(n) => n,
                None => {
                    frozen.push(card);
                    frozen.len() - 1
                }
            };
            payload["playlist"]["items"][i]["cue"] =
                json!({"card":index+1,"delay_seconds":link.delay_seconds});
        }
        payload["playlist"]["cards"] = json!(frozen);
        payload["playlist"]["card_epoch"] = json!(epoch);
        Ok(())
    }
}

pub(super) fn live(ui: &mut egui::Ui, s: &Value, run: &mut super::Control<'_>) {
    let list = &s["scene"]["playlist"];
    let cue = &list["card"];
    if let (Some(id), Some(version), Some(index), Some(ms)) = (
        cue["run"].as_u64(),
        cue["version"].as_u64(),
        cue["index"].as_u64(),
        cue["remaining_ms"].as_u64(),
    ) {
        ui.horizontal_wrapped(|ui| {
            let state = if cue["visible"] == true {
                "显示剩余"
            } else {
                "即将显示"
            };
            let motion = match cue["ticker"].as_str() {
                Some("left") => " · 向左滚动",
                Some("right") => " · 向右滚动",
                _ => "",
            };
            ui.label(format!(
                "第 {index} 项随场卡{motion} · {state} {} 秒",
                ms.div_ceil(1000)
            ));
            if ui
                .button(if cue["visible"] == true {
                    "撤下本项卡片"
                } else {
                    "取消本项卡片"
                })
                .clicked()
            {
                run.send(json!({"command":"hide_scene_card","run":id,"version":version}));
            }
        });
    }
    if list["linked"] == true && s["card"]["id"].is_string() {
        ui.weak("独立信息卡或卡组占用画面，遇到的随场卡会跳过。");
    }
}
