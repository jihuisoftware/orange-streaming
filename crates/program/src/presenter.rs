use serde::{Deserialize, Serialize};

/// Retained exchanges per operator conversation. A live desk may include
/// fewer exchanges in its model requests without deleting the rest.
pub const HISTORY_LIMIT: usize = 6;

/// Milliseconds of idle programme time before optional local inference.
pub const FOLLOWUP_DELAYS_MS: [u64; 4] = [0, 1500, 3000, 5000];
pub const DEFAULT_FOLLOWUP_DELAY_MS: u64 = FOLLOWUP_DELAYS_MS[1];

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

/// Conditions at the end of a push-to-talk gesture. Private audio never
/// crosses this boundary. The worker checks the revisions at admission.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dictation {
    pub scene_version: u64,
    pub renderer_pid: u32,
    pub generation: u64,
    pub memory_revision: u64,
    pub standby_revision: u64,
    pub review: bool,
    pub transcribed_ms: u64,
    pub sent_ms: u64,
}

impl Dictation {
    pub fn now_ms() -> Option<u64> {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_millis()
            .try_into()
            .ok()
    }
    pub const MAX_TRANSCRIPTION_MS: u64 = 15_000;
    pub fn elapsed_before_admission(&self, now_ms: u64) -> Option<u64> {
        let delivery = now_ms.checked_sub(self.sent_ms)?;
        (delivery <= 2000 && self.transcribed_ms <= Self::MAX_TRANSCRIPTION_MS)
            .then(|| self.transcribed_ms + delivery)
    }
}

#[test]
fn late_or_clock_reversed_dictation_is_never_dispatched() {
    let mut d = Dictation {
        scene_version: 1,
        renderer_pid: 10,
        generation: 0,
        memory_revision: 1,
        standby_revision: 0,
        review: true,
        transcribed_ms: 320,
        sent_ms: 100,
    };
    assert_eq!(d.elapsed_before_admission(117), Some(337));
    assert_eq!(d.elapsed_before_admission(99), None);
    assert_eq!(d.elapsed_before_admission(2101), None);
    d.transcribed_ms = u64::MAX;
    assert_eq!(d.elapsed_before_admission(105), None);
}
