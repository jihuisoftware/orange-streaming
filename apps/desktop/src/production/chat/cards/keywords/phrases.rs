//! A portable set only selects exact local cards and extra words. No
//! presenter action, source, timing, viewer data or approval crosses rooms.
use super::*;
use orange_program::scene::card::deck::MAX_CARDS;
use serde::{Deserialize, Serialize};

mod file;
#[cfg(test)]
mod tests;

type Key = [u8; 32];
const LIMIT: usize = 5;
const INVALID: &str = "请使用版本 1 的触发词表，最多 12 张卡，每张最多 5 个其他触发词。";
const WORD: &str = "每个触发词限 1 至 16 字，须含汉字或字母，请移除隐藏字符及换行。";
const CONFLICT: &str = "触发词重复，请检查已选卡片的标题和其他触发词。英文字母不区分大小写。";
const MISSING: &str = "未找到内容完全相同的回应卡。请先保存匹配的房间卡组，再载入触发词表。";
const SAMPLE: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/templates/PetStreet.orange-keywords"
));

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    #[serde(with = "crate::production::playlist::card_hex")]
    card: Key,
    aliases: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sheet {
    version: u8,
    responses: Vec<Response>,
}

fn entries(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|s| !s.is_empty())
}

impl Sheet {
    pub(super) fn from_selection(selection: &Selection) -> Self {
        let responses = selection
            .cards
            .iter()
            .map(|&card| Response {
                card,
                aliases: entries(selection.aliases.get(&card).map_or("", String::as_str))
                    .map(str::to_owned)
                    .collect(),
            })
            .collect();
        Self {
            version: 1,
            responses,
        }
    }

    fn validate(&self) -> Result<()> {
        if self.version != 1 || !(1..=MAX_CARDS).contains(&self.responses.len()) {
            return Err(INVALID);
        }
        let mut seen = BTreeSet::new();
        for item in &self.responses {
            if item.aliases.len() > LIMIT || !seen.insert(item.card) {
                return Err(INVALID);
            }
            for word in &item.aliases {
                if word.trim() != word
                    || !word.chars().any(char::is_alphabetic)
                    || word.chars().count() > TITLE_LIMIT
                    || word.chars().any(|c| c == '\u{00ad}')
                {
                    return Err(WORD);
                }
            }
        }
        Ok(())
    }

    pub(super) fn resolve(&self, cards: &CardLibrary, practice: bool) -> Result<Vec<(Key, Rule)>> {
        self.validate()?;
        let mut words = BTreeSet::new();
        let mut rules = Vec::new();
        for (key, spec) in cards.rows() {
            let Some(item) = self.responses.iter().find(|entry| entry.card == *key) else {
                continue;
            };
            let mut rule = Rule::from_card(spec, practice)?;
            for alias in &item.aliases {
                // Use the card title validator for control and directional characters.
                Spec {
                    title: alias.clone(),
                    ..spec.clone()
                }
                .validate(None)
                .map_err(|_| WORD)?;
            }
            rule.aliases.clone_from(&item.aliases);
            if !rule
                .words()
                .all(|word| words.insert(word.to_ascii_lowercase()))
            {
                return Err(CONFLICT);
            }
            rules.push((*key, rule));
        }
        if rules.len() != self.responses.len() {
            return Err(MISSING);
        }
        Ok(rules)
    }

    fn apply(&self, cards: &CardLibrary, selected: &mut Selection) -> Result<()> {
        let rules = self.resolve(cards, true)?;
        let mut next = Selection {
            limits: selected.limits,
            ..Default::default()
        };
        for (key, rule) in rules {
            next.cards.insert(key);
            next.aliases.insert(key, rule.aliases.join("\n"));
        }
        *selected = next;
        Ok(())
    }
}

fn lookup(selected: &Selection, cards: &CardLibrary, text: &str) -> Result<Option<Rule>> {
    let rules = Sheet::from_selection(selected).resolve(cards, true)?;
    Ok(rules
        .into_iter()
        .map(|(_, rule)| rule)
        .find(|rule| rule.matches(text)))
}

pub(super) fn try_message(
    ui: &mut egui::Ui,
    selected: &Selection,
    cards: &CardLibrary,
    trial: &mut String,
) {
    if selected.cards.is_empty() {
        trial.clear();
        return;
    }
    let open = ui.collapsing("试配一句评论", |ui| {
        ui.weak("仅检查文字匹配，不会发送、入队或触发动作。实际回应还受审核、来源和间隔限制。");
        ui.add(
            egui::TextEdit::singleline(trial)
                .hint_text("输入一句完整的示例评论")
                .char_limit(200),
        );
        if !trial.trim().is_empty() {
            match lookup(selected, cards, trial) {
                Ok(Some(rule)) => {
                    ui.strong(format!("匹配「{}」", rule.word));
                    ui.label(rule.spec.text);
                }
                Ok(None) => {
                    ui.label("没有匹配的回应卡。");
                }
                Err(e) => {
                    ui.colored_label(ui.visuals().warn_fg_color, e);
                }
            }
        }
    });
    if open.body_returned.is_none() {
        trial.clear();
    }
}

pub(super) fn editor(ui: &mut egui::Ui, key: &Key, card: &Spec, text: &mut String) {
    let count = entries(text).count();
    egui::CollapsingHeader::new(format!("其他触发词 · {}（{count}/{LIMIT}）", card.title))
        .id_salt(("keyword-aliases", key))
        .show(ui, |ui| {
            ui.weak("每行一个，最多 5 个，每个 1 至 16 字。卡片标题也可触发。");
            ui.add(
                egui::TextEdit::multiline(text)
                    .id_salt(("keyword-lines", key))
                    .desired_rows(3)
                    .char_limit(256)
                    .hint_text("例如小橘"),
            );
            if ui.small_button("只用卡片标题").clicked() {
                text.clear();
            }
        });
}

#[derive(Default)]
pub(super) struct Transfer {
    task: Option<file::Task>,
    pending: Option<Sheet>,
}
impl Transfer {
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        cards: &CardLibrary,
        selected: &mut Selection,
        note: &mut String,
    ) -> bool {
        if let Some(task) = &self.task {
            let Some(result) = task.poll() else {
                ui.spinner();
                ui.weak("正在处理触发词表…");
                return true;
            };
            self.task = None;
            match result {
                Ok(Some(file::Done::Loaded(sheet))) => self.pending = Some(sheet),
                Ok(Some(file::Done::Saved)) => {
                    *note = "已另存触发词表，仅包含卡片指纹和其他触发词。".into()
                }
                Ok(None) => {}
                Err(e) => *note = e.into(),
            }
        }
        if let Some(sheet) = &self.pending {
            ui.strong("检查待载入的触发词表");
            match sheet.resolve(cards, true) {
                Err(e) => {
                    ui.colored_label(ui.visuals().warn_fg_color, e);
                }
                Ok(rules) => {
                    for (_, rule) in rules {
                        ui.group(|ui| {
                            ui.horizontal_wrapped(|ui| {
                                for word in rule.words() {
                                    ui.label(format!("「{word}」"));
                                }
                            });
                            ui.label(rule.spec.text);
                        });
                    }
                    ui.weak("替换已选卡片和触发词，清除来源选择和角色动作。仍须重新核对，确认后才会自动回复。");
                    if ui.button("确认载入触发词表").clicked() {
                        match sheet.apply(cards, selected) {
                            Ok(()) => *note = "已载入，请重新检查来源、动作和授权限制。".into(),
                            Err(e) => *note = e.into(),
                        }
                        self.pending = None;
                        return true;
                    }
                }
            }
            if ui.button("取消载入触发词表").clicked() {
                self.pending = None;
            }
            return true;
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("宠物街触发词示例").clicked() {
                note.clear();
                match file::decode(SAMPLE) {
                    Ok(s) => self.pending = Some(s),
                    Err(e) => *note = e.into(),
                }
            }
            if ui.button("载入触发词表…").clicked() {
                note.clear();
                self.task = Some(file::Task::start(ui.ctx(), None));
            }
            if ui
                .add_enabled(
                    !selected.cards.is_empty(),
                    egui::Button::new("另存触发词表…"),
                )
                .clicked()
            {
                note.clear();
                let sheet = Sheet::from_selection(selected);
                match sheet.resolve(cards, true) {
                    Ok(_) => self.task = Some(file::Task::start(ui.ctx(), Some(sheet))),
                    Err(e) => *note = e.into(),
                }
            }
        });
        self.task.is_some() || self.pending.is_some()
    }
}
