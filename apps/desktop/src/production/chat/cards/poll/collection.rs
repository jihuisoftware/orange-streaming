//! Reusable poll prompts. The collection has no channel, voter, worker,
//! presenter or output handle. Installing a prompt only replaces draft fields.
use super::followup::{Key, MISSING as CARD_MISSING};
use super::{Board, Form, Result, egui, scenes::Routes};
use crate::production::playlist::CardLibrary;
use crate::production::playlist::preset::digest;
use orange_program::scene::{Scene, card::poll::MAX_CHOICES};
use serde::{Deserialize, Serialize};
mod file;
mod panel;
#[cfg(test)]
mod tests;

const LIMIT: usize = 24;
const INVALID: &str = "请使用版本 1 的 Orange 投票题单（1 至 24 题）。";
const MISSING: &str = "关联场景已修改或不存在，请只填入文字，或重新关联场景。";
const FULL: &str = "题单最多 24 题，请先移除不需要的题目。";
const ANSWERS: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/templates/PetStreetAnswers.orange-polls"
));
const EXAMPLE: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/templates/PetStreet.orange-polls"
));

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    scene_id: u32,
    scene_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    scene: Option<Link>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    card_sha256: Option<Key>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Question {
    question: String,
    seconds: u16,
    choices: Vec<Choice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Book {
    version: u8,
    questions: Vec<Question>,
}

impl Default for Book {
    fn default() -> Self {
        Self {
            version: 1,
            questions: vec![],
        }
    }
}

impl Link {
    fn resolve<'a>(&self, scenes: &'a [Scene]) -> Result<&'a Scene> {
        let scene = scenes
            .iter()
            .find(|s| s.id == self.scene_id)
            .ok_or(MISSING)?;
        if digest(scene)? != self.scene_sha256 {
            return Err(MISSING);
        }
        Ok(scene)
    }
}

impl Question {
    fn from_form(form: &Form, scenes: &[Scene], cards: &CardLibrary) -> Result<Self> {
        let mut choices = Vec::new();
        for (i, label) in form.choices.iter().enumerate() {
            let scene = match form.routes.slots.get(i).and_then(Option::as_ref) {
                Some(scene) => {
                    if !scenes.contains(scene) {
                        return Err(MISSING);
                    }
                    Some(Link {
                        scene_id: scene.id,
                        scene_sha256: digest(scene)?,
                    })
                }
                None => None,
            };
            let card_sha256 = form.cards.0.get(i).copied().flatten();
            if card_sha256.is_some_and(|key| cards.find(key.0).is_none()) {
                return Err(CARD_MISSING);
            }
            choices.push(Choice {
                card_sha256,
                label: label.trim().into(),
                scene,
            });
        }
        let entry = Self {
            question: form.question.trim().into(),
            seconds: form.seconds,
            choices,
        };
        entry.validate()?;
        Ok(entry)
    }

    fn validate(&self) -> Result<()> {
        if !(2..=MAX_CHOICES).contains(&self.choices.len()) {
            return Err(INVALID);
        }
        for choice in &self.choices {
            if let Some(link) = &choice.scene
                && (link.scene_id == 0
                    || link.scene_sha256.len() != 64
                    || !link
                        .scene_sha256
                        .bytes()
                        .all(|v| v.is_ascii_hexdigit() && !v.is_ascii_uppercase()))
            {
                return Err(INVALID);
            }
        }
        // Apply the same text and layout constraints as the live prompt.
        Board {
            question: self.question.clone(),
            choices: self.choices.iter().map(|c| c.label.clone()).collect(),
            seconds: self.seconds,
            sources: vec![],
            counts: None,
            continuation: None,
        }
        .graphic()?;
        Ok(())
    }

    fn fill(
        &self,
        form: &mut Form,
        scenes: &[Scene],
        cards: &CardLibrary,
        text_only: bool,
    ) -> Result<()> {
        self.validate()?;
        let mut links = super::followup::Links::default();
        let mut routes = Routes::default();
        if !text_only {
            for (slot, choice) in links.0.iter_mut().zip(&self.choices) {
                if let Some(key) = choice.card_sha256 {
                    cards.find(key.0).ok_or(CARD_MISSING)?;
                    *slot = Some(key);
                }
            }
            for (slot, choice) in routes.slots.iter_mut().zip(&self.choices) {
                if let Some(link) = &choice.scene {
                    *slot = Some(link.resolve(scenes)?.clone());
                }
            }
        }
        // Keep the operator's source exclusions. No partially resolved set
        // can alter the form, and no imported device identity can enter it.
        form.question.clone_from(&self.question);
        form.seconds = self.seconds;
        form.choices = self.choices.iter().map(|c| c.label.clone()).collect();
        form.cards = links;
        form.routes = routes;
        Ok(())
    }
}

impl Book {
    fn validate(&self) -> Result<()> {
        if self.version != 1 || !(1..=LIMIT).contains(&self.questions.len()) {
            return Err(INVALID);
        }
        for question in &self.questions {
            question.validate()?;
        }
        Ok(())
    }

    fn card_links(&self, cards: &CardLibrary) -> (usize, usize) {
        let keys = self
            .questions
            .iter()
            .flat_map(|q| &q.choices)
            .filter_map(|c| c.card_sha256);
        (
            keys.clone().count(),
            keys.filter(|key| cards.find(key.0).is_none()).count(),
        )
    }

    fn links(&self, scenes: &[Scene]) -> (usize, usize) {
        let mut checked = std::collections::BTreeMap::new();
        let mut count = 0;
        let mut missing = 0;
        for link in self
            .questions
            .iter()
            .flat_map(|q| &q.choices)
            .filter_map(|c| c.scene.as_ref())
        {
            count += 1;
            let digest = checked.entry(link.scene_id).or_insert_with(|| {
                scenes
                    .iter()
                    .find(|s| s.id == link.scene_id)
                    .and_then(|scene| digest(scene).ok())
            });
            missing += usize::from(digest.as_ref() != Some(&link.scene_sha256));
        }
        (count, missing)
    }
}

#[derive(Default)]
pub(crate) struct Library {
    pub(in crate::production::chat) cards: CardLibrary,
    book: Book,
    draft: Form,
    selected: usize,
    pending: Option<Book>,
    file: Option<file::Task>,
    dirty: bool,
    note: &'static str,
    confirm: Option<Action>,
}
enum Action {
    Remove,
    Replace(Question),
}

impl Library {
    pub(crate) fn sync_cards(&mut self, cards: &[orange_program::scene::card::Spec]) {
        self.cards.update(cards);
    }

    fn install(&mut self, mut book: Book, scenes: &[Scene], text_only: bool) -> Result<()> {
        book.validate()?;
        if self.book.questions.len() + book.questions.len() > LIMIT {
            return Err(FULL);
        }
        if text_only {
            for q in &mut book.questions {
                for choice in &mut q.choices {
                    choice.card_sha256 = None;
                    choice.scene = None;
                }
            }
        } else if book.card_links(&self.cards).1 > 0 {
            return Err(CARD_MISSING);
        } else if book.links(scenes).1 > 0 {
            return Err(MISSING);
        }
        self.selected = self.book.questions.len();
        self.book.questions.append(&mut book.questions);
        self.changed("题目已追加到题单，草稿和节目保持不变。");
        Ok(())
    }

    fn changed(&mut self, note: &'static str) {
        self.confirm = None;
        self.note = note;
        self.dirty = true;
    }

    fn append(&mut self, form: &Form, scenes: &[Scene]) -> Result<()> {
        if self.book.questions.len() >= LIMIT {
            return Err(FULL);
        }
        let entry = Question::from_form(form, scenes, &self.cards)?;
        self.selected = self.book.questions.len();
        self.book.questions.push(entry);
        self.changed("已将当前问题加入题单。");
        Ok(())
    }
}
