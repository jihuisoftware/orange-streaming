//! A lane may keep one previous closed GOP while playing or learning the
//! current one. Re-entering either history always starts at its own IDR.
use super::{Cycle, Message, SECOND};

#[derive(Default)]
pub(in crate::native::parallel) struct Cache {
    playing: Option<Box<Cycle>>,
    previous: Option<Box<Cycle>>,
    // Offset of a still restart in this programme second. No more than
    // one such insertion, always back to the normal IDR on the next second.
    offset: usize,
    used: usize,
    last_key: bool,
}

impl Cache {
    pub(in crate::native::parallel) fn ready(&self) -> bool {
        self.playing.is_some()
    }

    pub(in crate::native::parallel) fn encoded(
        &mut self,
        packets: &[Message],
        cycle: Option<Box<Cycle>>,
    ) {
        for packet in packets {
            if let Message::Video(_, data) = packet {
                self.account(data);
            }
        }
        if let Some(cycle) = cycle {
            self.playing = Some(cycle);
        }
    }

    fn account(&mut self, data: &[u8]) {
        self.used = self.used.saturating_add(data.len());
        self.last_key = data.first() == Some(&0x17);
    }

    fn start(&self, cycle: &mut Cycle, pixels: &[u8], frame: usize) -> bool {
        if frame != 0 {
            // Only a still can change phase. Never replay an adjacent IDR
            // or spend more than the remaining per-second payload budget.
            if self.offset != 0
                || self.last_key
                || frame + 1 >= cycle.group.len()
                || !cycle.history.still()
            {
                return false;
            }
            let count = cycle.group.len() - frame;
            let needed = cycle.group[..count].iter().map(|v| v.len()).sum::<usize>();
            if needed > cycle.limit.saturating_sub(self.used) {
                return false;
            }
        }
        cycle.history.matches(0, pixels)
    }

    pub(in crate::native::parallel) fn lookup(
        &mut self,
        pixels: &[u8],
        at: u64,
        step: u64,
        join: bool,
    ) -> Option<(Message, bool)> {
        let frame = ((at % SECOND) / step) as usize;
        if frame == 0 {
            self.offset = 0;
            self.used = 0;
        }

        let mut active = self.playing.take();
        let mut restarted = false;
        let mut index = frame - self.offset;
        let continued = active.as_mut().is_some_and(|cycle| {
            if join && frame != 0 {
                restarted = self.start(cycle, pixels, frame);
                restarted
            } else {
                cycle.history.matches(index, pixels)
            }
        });
        if !continued {
            let mut prior = self.previous.take();
            if prior
                .as_mut()
                .is_some_and(|cycle| self.start(cycle, pixels, frame))
            {
                self.previous = active;
                active = prior;
                restarted = true;
            } else {
                // A failed prediction chain can only return from frame zero.
                self.previous = active.or(prior);
                return None;
            }
        }
        if restarted {
            self.offset = frame;
            index = 0;
        }
        let cycle = active?;
        let data = cycle.group[index].clone();
        self.account(&data);
        self.playing = Some(cycle);
        Some((Message::Video((at / 48) as u32, data), restarted))
    }
}

#[cfg(test)]
mod tests;
