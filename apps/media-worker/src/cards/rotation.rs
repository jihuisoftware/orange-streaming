//! A cycle contains a gap after each card, except at the end of a finite
//! presentation. Positions are derived from the 48 kHz programme clock.
use orange_program::scene::card::{
    FADE_SAMPLES,
    deck::{Deck, Edit},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cursor {
    pub index: usize,
    pub round: u64,
    pub gap: bool,
    pub elapsed: u64,
    pub remaining: u64,
}
pub(super) struct Clock {
    ends: Vec<u64>,
    cycle: u64,
    limit: Option<u64>,
    gap: u64,
    pub rounds: u16,
    last_sample: Option<u64>,
    offset: u64,
    pub paused: bool,
    paused_card: Option<Cursor>,
    pub pending: Option<Edit>,
}

impl Clock {
    /// Construct only after validating the deck. No text survives preparation.
    pub fn new(deck: &Deck) -> Self {
        let gap = u64::from(deck.gap_seconds) * 48000;
        let mut cycle = 0;
        let ends = deck
            .cards
            .iter()
            .map(|c| {
                let end = cycle + c.duration().unwrap();
                cycle = end + gap;
                end
            })
            .collect();
        Self {
            ends,
            cycle,
            limit: deck.total_seconds().map(|s| s * 48000),
            gap,
            rounds: deck.rounds,
            last_sample: None,
            offset: 0,
            paused: false,
            paused_card: None,
            pending: None,
        }
    }
    pub fn cursor(&self) -> Option<Cursor> {
        if self.limit.is_some_and(|end| self.offset >= end) {
            return None;
        }
        let pos = self.offset % self.cycle;
        let round = self.offset / self.cycle + 1;
        let index = self.ends.partition_point(|end| *end + self.gap <= pos);
        let end = self.ends[index];
        let start = if index == 0 {
            0
        } else {
            self.ends[index - 1] + self.gap
        };
        let gap = pos >= end;
        let elapsed = pos - if gap { end } else { start };
        let remaining = if gap { end + self.gap - pos } else { end - pos };
        Some(Cursor {
            index,
            round,
            gap,
            elapsed,
            remaining,
        })
    }
    /// A pause during a fade must leave the text legible. Skip the rest
    /// of that fade on resume without moving the programme cursor. A
    /// different visit, including another round of one card, fades normally.
    pub fn paint_elapsed(&self, cur: &Cursor) -> u64 {
        if let Some(held) = &self.paused_card
            && !cur.gap
            && held.index == cur.index
            && held.round == cur.round
        {
            if held.remaining <= FADE_SAMPLES {
                return (cur.elapsed + cur.remaining).saturating_sub(FADE_SAMPLES);
            }
            return cur.elapsed.max(FADE_SAMPLES);
        }
        cur.elapsed
    }

    pub fn request(&mut self, op: Edit) -> bool {
        if self.last_sample.is_none()
            || self.pending.is_some()
            || self.cursor().is_none()
            || (self.paused != (op == Edit::Resume))
        {
            return false;
        }
        self.pending = Some(op);
        true
    }

    // An operator command takes priority over a simultaneous automatic
    // boundary. Never skip two cards when 'next' arrives on the last frame.
    pub fn tick(&mut self, sample: u64) -> Option<&'static str> {
        let Some(prev) = self.last_sample.replace(sample) else {
            return Some("shown");
        };
        let before = self.cursor()?;
        match self.pending.take() {
            Some(Edit::Pause) => {
                self.paused = true;
                self.paused_card = (!before.gap).then_some(before);
                return Some("paused");
            }
            Some(Edit::Resume) => {
                self.paused = false;
                return Some("resumed");
            }
            Some(Edit::Next) => {
                self.offset += before.remaining + if before.gap { 0 } else { self.gap };
                return Some("advanced");
            }
            None if self.paused => return None,
            None => self.offset = self.offset.saturating_add(sample.saturating_sub(prev)),
        }
        let after = self.cursor()?;
        if before.index != after.index || before.round != after.round || before.gap != after.gap {
            Some(if after.gap { "gap" } else { "shown" })
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::scene::card::Spec;
    fn clock(gap_seconds: u16, rounds: u16) -> Clock {
        let d = Deck {
            cards: [3, 4]
                .into_iter()
                .map(|seconds| Spec {
                    text: "test".into(),
                    seconds,
                    ..Default::default()
                })
                .collect(),
            rounds,
            gap_seconds,
            ..Default::default()
        };
        d.validate().unwrap();
        Clock::new(&d)
    }
    #[test]
    fn pausing_either_fade_keeps_text_visible_without_advancing_the_clock() {
        for step in [1600, 1920] {
            for at in [0, step, 3 * 48000 - step] {
                let mut c = clock(1, 2);
                c.tick(0);
                c.tick(at);
                let before = c.cursor().unwrap();
                assert!(c.request(Edit::Pause));
                c.tick(at + step);
                c.tick(at + 48000);
                assert!(c.request(Edit::Resume));
                c.tick(at + 48000 + step);
                let cur = c.cursor().unwrap();
                assert_eq!(cur, before);
                assert!((FADE_SAMPLES..=144000 - FADE_SAMPLES).contains(&c.paint_elapsed(&cur)));
                c.tick(4 * 48000 + step);
                assert!(c.cursor().unwrap().gap);
                assert!(c.request(Edit::Pause));
                c.tick(5 * 48000);
                assert!(c.cursor().unwrap().gap);
                assert!(c.request(Edit::Resume));
                c.tick(6 * 48000);
                c.tick(7 * 48000);
                let next = c.cursor().unwrap();
                assert_eq!(next.index, 1);
                assert_eq!(c.paint_elapsed(&next), 0);
            }
        }
    }
    #[test]
    fn both_rates_use_exact_boundaries_and_omit_the_last_gap() {
        for step in [1920u64, 1600] {
            for gap in [0u16, 2] {
                let mut c = clock(gap, 2);
                let g = u64::from(gap);
                let end = (14 + 3 * g) * 48000;
                let mut events = Vec::new();
                for at in (0..=end).step_by(step as usize) {
                    let action = c.tick(at + 45600);
                    if let Some(cur) = c.cursor() {
                        if action.is_some() {
                            events.push((at / 48000, cur.index, cur.round, cur.gap));
                        }
                        assert_eq!(cur.elapsed % step, 0);
                    } else {
                        assert_eq!(at, end);
                    }
                }
                assert_eq!(
                    events.iter().copied().filter(|e| !e.3).collect::<Vec<_>>(),
                    vec![
                        (0, 0, 1, false),
                        (3 + g, 1, 1, false),
                        (7 + 2 * g, 0, 2, false),
                        (10 + 3 * g, 1, 2, false)
                    ]
                );
                assert_eq!(events.len(), if g == 0 { 4 } else { 7 });
            }
        }
    }
    #[test]
    fn pause_freezes_the_elapsed_frame_and_the_gap() {
        let mut c = clock(2, 2);
        assert!(!c.request(Edit::Next));
        c.tick(0);
        for sample in [48000, 11 * 48000] {
            c.tick(sample);
            let current = c.cursor();
            assert!(c.request(Edit::Pause));
            assert!(!c.request(Edit::Pause));
            c.tick(sample + 1920);
            assert!(!c.request(Edit::Next));
            c.tick(sample + 6 * 48000);
            assert_eq!(c.cursor(), current);
            assert!(c.request(Edit::Resume));
            c.tick(sample + 7 * 48000);
            assert_eq!(c.cursor(), current);
        }
        assert!(c.cursor().unwrap().gap);
        assert!(c.request(Edit::Next));
        c.tick(20 * 48000);
        assert_eq!(c.cursor().unwrap().index, 1);
        assert_eq!(c.cursor().unwrap().elapsed, 0);
    }
    #[test]
    fn next_at_timeout_and_large_clock_jumps_have_deterministic_results() {
        let mut c = clock(1, 0);
        c.tick(0);
        c.tick(3 * 48000 - 1600);
        assert!(c.request(Edit::Next));
        c.tick(3 * 48000);
        assert_eq!(c.cursor().unwrap().index, 1);
        c.tick((3 + 90000) * 48000);
        assert_eq!(c.cursor().unwrap().round, 10001);
        let mut last = clock(0, 1);
        last.tick(0);
        last.tick(3 * 48000);
        assert!(last.request(Edit::Next));
        last.tick(3 * 48000 + 1920);
        assert!(last.cursor().is_none());
    }
}
