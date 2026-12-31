//! A saved deck contains operator-authored text only. Live chat identities,
//! requests and confirmations are not part of the portable format.
use super::Spec;
use serde::{Deserialize, Serialize};

pub const MAX_CARDS: usize = 12;
pub const MAX_BYTES: u64 = 48 * 1024;
pub const MAX_ROUNDS: u16 = 999;
pub const MAX_GAP: u16 = 3600;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Deck {
    pub version: u8,
    pub cards: Vec<Spec>,
    /// Zero means repeat until stopped.
    pub rounds: u16,
    pub gap_seconds: u16,
}

impl Default for Deck {
    fn default() -> Self {
        Self {
            version: 1,
            cards: Vec::new(),
            rounds: 1,
            gap_seconds: 0,
        }
    }
}
impl Deck {
    /// Use the same limits for a portable list, a room draft and a restored profile.
    pub fn from_json(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() as u64 > MAX_BYTES {
            return Err("信息卡文件过大");
        }
        let deck: Self =
            serde_json::from_slice(bytes).map_err(|_| "无法识别信息卡文件，请核对格式和版本")?;
        deck.validate()?;
        Ok(deck)
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.version != 1 || !(1..=MAX_CARDS).contains(&self.cards.len()) {
            return Err("请使用版本 1 的信息卡列表，每份包含 1 至 12 张");
        }
        if self.rounds > MAX_ROUNDS || self.gap_seconds > MAX_GAP {
            return Err("请检查信息卡轮数和间隔");
        }
        for card in &self.cards {
            card.validate(None)?;
            if card.seconds == 0 {
                return Err("轮播中的每张信息卡需要设置显示时长");
            }
        }
        Ok(())
    }
    /// No empty interval follows the final card.
    pub fn total_seconds(&self) -> Option<u64> {
        if self.rounds == 0 || self.cards.is_empty() {
            return None;
        }
        let gap = u64::from(self.gap_seconds);
        let cycle = self
            .cards
            .iter()
            .map(|c| u64::from(c.seconds) + gap)
            .sum::<u64>();
        Some(cycle * u64::from(self.rounds) - gap)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Edit {
    Pause,
    Resume,
    Next,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Spec {
        Spec {
            text: "Open now".into(),
            seconds: 3,
            ..Default::default()
        }
    }

    #[test]
    fn saved_motion_is_optional_timed_and_never_moderated() {
        use crate::scene::{
            card::{Origin, QUESTION, ticker::Ticker},
            ticker::Direction,
        };
        let mut d = Deck::from_json(include_bytes!(
            "../../../../../assets/templates/PetStreetTicker.orange-cards"
        ))
        .unwrap();
        assert_eq!(d.total_seconds(), Some(30));
        let wire = json!(d);
        assert!(wire["cards"][0].get("scroll").is_none());
        assert_eq!(wire["cards"][1]["scroll"], "left");
        assert_eq!(wire["cards"][2]["scroll"], "right");
        assert_eq!(
            Deck::from_json(&serde_json::to_vec(&d).unwrap()).unwrap(),
            d
        );
        let mut bad = wire;
        bad["cards"][2]["scroll"] = json!("unknown");
        assert!(serde_json::from_value::<Deck>(bad).is_err());
        let origin = Some(Origin {
            target: 1,
            connection: 2,
        });
        let spec = &mut d.cards[1];
        spec.title = QUESTION.into();
        assert!(spec.validate(origin).is_err());
        spec.title = "主播回复".into();
        assert!(spec.validate_reply(origin).is_err());
        assert!(
            Ticker {
                spec: spec.clone(),
                direction: Direction::Right,
                reply: false
            }
            .validate(None)
            .is_err()
        );
        spec.seconds = 0;
        assert!(spec.validate(None).is_err());
    }

    #[test]
    fn reject_unbounded_or_ambiguous_decks() {
        let mut d = Deck::default();
        assert!(d.validate().is_err());
        d.cards = vec![sample(); MAX_CARDS + 1];
        assert!(d.validate().is_err());
        d.cards.truncate(MAX_CARDS);
        assert!(d.validate().is_ok());
        d.gap_seconds = MAX_GAP + 1;
        assert!(d.validate().is_err());
        d.gap_seconds = 2;
        d.rounds = MAX_ROUNDS + 1;
        assert!(d.validate().is_err());
        d.rounds = 3;
        assert_eq!(d.total_seconds(), Some(178));
        d.rounds = 0;
        assert!(d.total_seconds().is_none());
        d.cards[0].seconds = 0;
        assert!(d.validate().is_err());
        d.cards[0] = sample();
        for key in ["author", "origin", "id", "token", "reviewed"] {
            let mut wire = json!(d);
            wire["cards"][0][key] = json!("forbidden");
            assert!(serde_json::from_value::<Deck>(wire).is_err());
        }
    }

    #[test]
    fn all_cards_fit_the_existing_control_envelope() {
        let d = Deck {
            cards: vec![
                Spec {
                    scroll: Some(crate::scene::ticker::Direction::Right),
                    title: "🟠".repeat(16),
                    text: "🟠".repeat(72),
                    seconds: 120,
                    ..Default::default()
                };
                MAX_CARDS
            ],
            gap_seconds: MAX_GAP,
            rounds: MAX_ROUNDS,
            ..Default::default()
        };
        d.validate().unwrap();
        let wire = json!({"token":"a".repeat(64),"session_id":"a".repeat(32),"command":"show_card",
            "edit":{"id":"a".repeat(32),"scene":u64::MAX,"expected":u64::MAX,"gate":u64::MAX,
                "issued_ms":u64::MAX,"origin":null,"spec":d}});
        assert!(serde_json::to_vec(&wire).unwrap().len() < 8192);
    }
}
