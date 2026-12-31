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
    early_idr: bool,
    used: usize,
    last_key: bool,
}

impl Cache {
    pub(in crate::native::parallel) fn ready(&self) -> bool {
        self.playing.is_some()
    }

    pub(in crate::native::parallel) fn join_frame(&self) -> Option<usize> {
        let cycle = self.playing.as_ref()?;
        cycle.midpoint.then_some(cycle.group.len() / 2)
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
    fn start(&self, cycle: &mut Cycle, pixels: &[u8], frame: usize) -> Option<usize> {
        let mut first = 0;
        if frame != 0 {
            if self.early_idr
                || self.last_key
                || frame + 1 >= cycle.group.len()
                || !cycle.history.still()
            {
                return None;
            }
            // Use only a single contiguous chain for the remaining ticks.
            // A split group may start at either verified IDR, never at a P
            // picture and never with a second mid-second keyframe.
            let count = cycle.group.len() - frame;
            if cycle.split != 0 {
                if frame >= cycle.split {
                    first = cycle.split;
                } else if count > cycle.split {
                    return None;
                }
            }
            let needed = cycle.group[first..first + count]
                .iter()
                .map(|v| v.len())
                .sum::<usize>();
            if needed > cycle.limit.saturating_sub(self.used) {
                return None;
            }
        }
        cycle.history.matches(first, pixels).then_some(first)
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
            self.early_idr = false;
            self.used = 0;
        }

        let mut active = self.playing.take();
        let mut restarted = false;
        let mut index = frame - self.offset;
        let continued = active.as_mut().is_some_and(|cycle| {
            // A prepared moving sequence has two independently coded starts.
            // Continue feeding the current subscribers in order. A new one
            // ignores deltas until the next IDR (at most 12 or 14 ticks).
            // Never rotate a moving sequence or serve a mismatched phase.
            if cycle.midpoint {
                return cycle.history.matches(index, pixels);
            }
            if frame != 0 && (join || (cycle.split != 0 && index == cycle.split)) {
                let Some(first) = self.start(cycle, pixels, frame) else {
                    return false;
                };
                index = first;
                restarted = join;
                true
            } else {
                cycle.history.matches(index, pixels)
            }
        });
        if !continued {
            let mut prior = self.previous.take();
            if let Some(first) = prior
                .as_mut()
                .and_then(|cycle| self.start(cycle, pixels, frame))
            {
                index = first;
                self.previous = active;
                active = prior;
                restarted = true;
            } else {
                // A failed prediction chain can only return from frame zero.
                self.previous = active.or(prior);
                return None;
            }
        }
        self.offset = frame - index;
        let cycle = active?;
        let data = cycle.group[index].clone();
        if frame != 0 && data[0] == 0x17 {
            self.early_idr = true;
        }
        self.account(&data);
        self.playing = Some(cycle);
        Some((Message::Video((at / 48) as u32, data), restarted))
    }
}

#[cfg(test)]
mod tests;
