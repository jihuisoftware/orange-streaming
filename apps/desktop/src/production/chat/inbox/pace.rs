//! Rolling arrival-time limit for ordinary questions, scoped to this
//! destination and chat. Message IDs are still checked by the inbox.
use super::{HashMap, Key};

const WINDOW: i64 = 10;
const BURST: usize = 3;

pub(in crate::production::chat) struct Pace {
    pub enabled: bool,
    pub limited: u64,
    times: HashMap<Key, [i64; BURST]>,
}
impl Default for Pace {
    fn default() -> Self {
        Self {
            enabled: true,
            limited: 0,
            times: HashMap::new(),
        }
    }
}
impl Pace {
    pub(super) fn expire(&mut self, now: i64) {
        self.times
            .retain(|_, a| a[BURST - 1].saturating_add(WINDOW) > now);
    }
    pub(super) fn admit(&mut self, author: Key, now: i64) -> bool {
        if !self.enabled {
            self.times.clear();
            return true;
        }
        let times = self.times.entry(author).or_insert([i64::MIN; BURST]);
        if times[0].saturating_add(WINDOW) > now {
            self.limited += 1;
            return false;
        }
        times.rotate_left(1);
        times[BURST - 1] = now;
        true
    }
}
