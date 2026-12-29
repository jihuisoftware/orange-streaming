//! A one-off operator question. No chat identity, voice submission or
//! conversation context is part of this request.
use super::Picks;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub scene: u64,
    pub renderer: u32,
    pub standby: u64,
    pub host: u64,
    pub prior: u64,
    pub sources: Picks,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
pub enum Draft {
    Manual {},
    Model { model: String, question: String },
}
impl Draft {
    pub fn valid(&self) -> bool {
        match self {
            Self::Manual {} => true,
            Self::Model { model, question } => {
                !model.is_empty()
                    && model.trim() == model
                    && model.len() <= 256
                    && !model.chars().any(char::is_control)
                    && !model.ends_with(":cloud")
                    && !model.ends_with("-cloud")
                    && !question.trim().is_empty()
                    && question.chars().count() <= 800
            }
        }
    }
}

#[test]
fn guided_manual_requests_cannot_smuggle_an_unreviewed_line() {
    use serde_json::json;
    for value in [
        json!({"method":"manual","text":"skip review"}),
        json!({"method":"model","model":"local","question":"hello","audience":true}),
        json!({"method":"manual","question":"private"}),
    ] {
        assert!(serde_json::from_value::<Draft>(value).is_err());
    }
    for model in ["", " cloud", "demo:cloud", "test-cloud", "demo\nmodel"] {
        assert!(
            !Draft::Model {
                model: model.into(),
                question: "价格？".into()
            }
            .valid()
        );
    }
    assert!(
        !Draft::Model {
            model: "local".into(),
            question: "提".repeat(801)
        }
        .valid()
    );
}
