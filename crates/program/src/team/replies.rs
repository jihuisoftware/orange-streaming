//! Moderated replies from the team console. Only the server's current
//! draft ID can be approved. Older consoles continue using model review.
use serde::{Deserialize, Serialize};

pub const LIMIT: usize = 2000;
pub const LIFETIME: i64 = 120;

pub fn valid(text: &str) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= LIMIT
        && !text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Desk {
    pub can_approve: bool,
    pub draft: Option<Draft>,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub id: i64,
    pub comment: i64,
    pub author: i64,
    pub text: String,
    pub remaining_seconds: i64,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub draft: i64,
    pub author: i64,
    pub reviewer: i64,
    pub finished: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team::AudienceOp;
    use serde_json::json;
    #[test]
    fn team_reply_review_cannot_replace_the_words_or_inject_a_model() {
        let mut v = json!({"kind":"review_reply","comment":19,"draft":42,"approve":true});
        assert!(serde_json::from_value::<AudienceOp>(v.clone()).is_ok());
        for k in ["text", "model", "author", "user", "question"] {
            v[k] = "replacement".into();
            assert!(serde_json::from_value::<AudienceOp>(v.clone()).is_err());
            v.as_object_mut().unwrap().remove(k);
        }
    }
    #[test]
    fn team_reply_validates_audible_content_and_length() {
        assert!(valid(&"橘".repeat(2000)));
        assert!(valid("一行\n第二行"));
        for text in ["", "  \n ", "bad\0line", &"橘".repeat(2001)] {
            assert!(!valid(text));
        }
    }
}
