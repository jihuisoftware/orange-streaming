//! Audio approval belongs to one live edit. Never store it in a card or deck.
use super::{Content, Result, Show, Spec};
#[cfg(target_os = "macos")]
use crate::apple_speech as orange_voice;
use orange_program::presenter::Voice;

const INVALID: &str = "invalid card narration";
const MAX_SAMPLES: usize = 120 * 48_000;

impl Show {
    pub(super) fn script(&self, has_host: bool) -> Result<Vec<Option<Spec>>> {
        if self.read_aloud.is_empty() {
            return Ok(Vec::new());
        }
        if has_host || self.origin.is_some() {
            return Err(INVALID);
        }
        let cards = match &self.spec {
            Content::One(spec) => std::slice::from_ref(spec),
            Content::Scroll { ticker } if !ticker.reply => std::slice::from_ref(&ticker.spec),
            Content::Rotation(deck) => &deck.cards[..],
            _ => return Err(INVALID),
        };
        let mut plan = vec![None; cards.len()];
        let mut last = 0;
        for &number in &self.read_aloud {
            if number <= last || number > cards.len() || cards[number - 1].seconds == 0 {
                return Err(INVALID);
            }
            plan[number - 1] = Some(cards[number - 1].clone());
            last = number;
        }
        Ok(plan)
    }
}

#[derive(Default)]
pub(super) struct Readings {
    clips: Vec<Option<Vec<i16>>>,
    delay: usize,
}

impl Readings {
    pub(super) fn prepare(
        plan: &[Option<Spec>],
        delay_ms: u16,
        cancelled: impl Fn() -> bool,
    ) -> Result<Self> {
        Self::render(plan, delay_ms, |body| {
            if cancelled() {
                return Err("card changed");
            }
            orange_voice::programme_pcm_with(body, &Voice::default(), &cancelled)
                .map_err(|_| "card voice unavailable")?
                .ok_or("card changed")
        })
    }

    fn render(
        plan: &[Option<Spec>],
        delay_ms: u16,
        mut synthesize: impl FnMut(&str) -> Result<Vec<i16>>,
    ) -> Result<Self> {
        let delay = usize::from(delay_ms) * 48;
        let mut clips = Vec::with_capacity(plan.len());
        let mut remaining = MAX_SAMPLES;
        for entry in plan {
            let Some(card) = entry else {
                clips.push(None);
                continue;
            };
            let clip = synthesize(card.text.trim())?;
            if clip.is_empty() {
                return Err("card voice unavailable");
            }
            if clip.len() > remaining || clip.len() + delay > usize::from(card.seconds) * 48000 {
                return Err("card voice too long");
            }
            remaining -= clip.len();
            clips.push(Some(clip));
        }
        Ok(Self { clips, delay })
    }

    pub(super) fn selected(&self, index: usize) -> bool {
        self.clips.get(index).is_some_and(Option::is_some)
    }

    /// Read by local visit time, without moving a second cursor. Gaps,
    /// paused frames and a resume at the previous sample supply no audio.
    pub(super) fn mix(&self, index: usize, elapsed: u64, output: &mut [i16]) {
        let Some(Some(clip)) = self.clips.get(index) else {
            return;
        };
        let at = elapsed as usize;
        let start = at.saturating_sub(self.delay).min(clip.len());
        let pad = self.delay.saturating_sub(at).min(output.len());
        let n = (output.len() - pad).min(clip.len() - start);
        output[pad..pad + n].copy_from_slice(&clip[start..start + n]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn edit(selection: &[usize]) -> Show {
        let one = Spec {
            title: "Hidden".into(),
            text: "First".into(),
            seconds: 3,
            ..Default::default()
        };
        let two = Spec {
            text: "Second".into(),
            ..one.clone()
        };
        serde_json::from_value(
            json!({"id":"a".repeat(32),"expected":0,"gate":0,"scene":1,"issued_ms":0,
        "spec":{"version":1,"cards":[one,two],"gap_seconds":1,"rounds":2},"read_aloud":selection}),
        )
        .unwrap()
    }

    #[test]
    fn approval_is_live_only_and_never_reads_a_viewer_or_reply() {
        for bad in [&[0][..], &[3], &[1, 1], &[2, 1]] {
            assert!(edit(bad).script(false).is_err());
        }
        let mut s = edit(&[1]);
        assert!(s.script(true).is_err());
        let mut spec = Spec {
            text: "Hi".into(),
            ..Default::default()
        };
        s.spec = Content::Reply {
            reply: spec.clone(),
        };
        assert!(s.script(false).is_err());
        s.spec = Content::One(spec.clone());
        s.origin = Some(super::super::Origin {
            target: 1,
            connection: 8,
        });
        assert!(s.script(false).is_err());
        s.origin = None;
        spec.seconds = 0;
        s.spec = Content::One(spec);
        assert!(s.script(false).is_err());
        s.read_aloud.clear();
        assert!(s.script(true).unwrap().is_empty());
    }

    #[test]
    fn public_bodies_fit_their_windows_and_replay_from_local_time() {
        let edit = edit(&[2]);
        let plan = edit.script(false).unwrap();
        let mut count = 0;
        let lines = Readings::render(&plan, 1, |body| {
            assert_eq!(body, "Second");
            count += 1;
            Ok(vec![1, 2, 3, 4])
        })
        .unwrap();
        assert_eq!(count, 1);
        let block = |i, t| {
            let mut out = [0; 4];
            lines.mix(i, t, &mut out);
            out
        };
        assert_eq!(block(0, 48), [0; 4]);
        assert_eq!(block(1, 46), [0, 0, 1, 2]);
        assert_eq!(block(1, 50), [3, 4, 0, 0]);
        assert_eq!(block(1, 52), [0; 4]);
        assert_eq!(block(1, 48), [1, 2, 3, 4]);
        assert!(Readings::render(&plan, 1, |_| Ok(vec![1; 144000])).is_err());
        assert!(Readings::render(&plan, 0, |_| Ok(vec![])).is_err());
        assert!(Readings::render(&plan, 0, |_| Err("voice offline")).is_err());
    }
}
