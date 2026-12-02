use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Presenter {
    pub persona: String,
    pub background: String,
    pub voice: Voice,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Voice {
    /// Empty selects the first installed simplified-Chinese Windows voice.
    pub id: String,
    pub rate_percent: u16,
    pub pitch_percent: u16,
}
impl Default for Voice {
    fn default() -> Self {
        Self {
            id: String::new(),
            rate_percent: 100,
            pitch_percent: 100,
        }
    }
}
impl Voice {
    pub fn validate(&self) -> Result<(), String> {
        if self.id.len() > 512
            || self.id.chars().any(char::is_control)
            || !(60..=160).contains(&self.rate_percent)
            || !(70..=140).contains(&self.pitch_percent)
        {
            return Err("音色标识、语速或音高超出范围".into());
        }
        Ok(())
    }
}
impl Presenter {
    pub fn validate(&self) -> Result<(), String> {
        if self.persona.chars().count() > 400 || self.background.chars().count() > 800 {
            return Err("角色人设最多 400 字，背景资料最多 800 字".into());
        }
        self.voice.validate()
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledVoice {
    pub id: String,
    pub name: String,
    pub language: String,
}
