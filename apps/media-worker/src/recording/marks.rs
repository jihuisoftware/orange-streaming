//! Session-scoped operator marks. Read the segment and video time under
//! the writer's progress lock, then queue one private local journal entry.
use super::{Recorder, Value, json, mpsc};
use orange_sessions::marks::{Category, LIMIT, Request};

pub(super) fn flv_picture_ms(elapsed: u32, payload: &[u8]) -> Option<u64> {
    if payload.len() <= 5 || payload[0] & 15 != 7 || payload[1] != 1 {
        return None;
    }
    let offset = i32::from_be_bytes([payload[2], payload[3], payload[4], 0]) >> 8;
    u64::from(elapsed).checked_add_signed(i64::from(offset))
}

#[cfg(test)]
mod tests;

struct Last {
    run: u64,
    part: u32,
    at_ms: u64,
    category: Category,
    saved: Option<bool>,
    receipt: mpsc::Receiver<bool>,
}

#[derive(Default)]
pub(super) struct State {
    version: u32,
    last: Option<Last>,
}

impl State {
    fn pending(&mut self) -> bool {
        let Some(last) = &mut self.last else {
            return false;
        };
        if last.saved.is_none() {
            last.saved = match last.receipt.try_recv() {
                Ok(saved) => Some(saved),
                Err(mpsc::TryRecvError::Disconnected) => Some(false),
                Err(mpsc::TryRecvError::Empty) => None,
            };
        }
        last.saved.is_none()
    }
    pub(super) fn snapshot(&mut self, online: bool) -> Value {
        let ready = !self.pending() && online && self.version < LIMIT;
        let last = self.last.as_ref().map(|m| {
            json!({
                "run":m.run,"part":m.part,"at_ms":m.at_ms,"category":m.category,
                "state":match m.saved {Some(true)=>"saved",Some(false)=>"failed",None=>"saving"}
            })
        });
        json!({"version":self.version,"ready":ready,"last":last})
    }
}

impl Recorder {
    pub fn bookmark(&self, mark: Request) -> Result<u32, &'static str> {
        if !mark.valid() {
            return Err("invalid recording mark");
        }
        let history = self
            .history
            .as_ref()
            .ok_or("recording history unavailable")?;
        let current = self.job.lock().unwrap();
        Self::check(current.as_ref(), Some(mark.run))?;
        let job = current
            .as_ref()
            .filter(|j| j.tx.is_some() && !j.paused && !j.thread.is_finished())
            .ok_or("recording inactive")?;
        let (path, at_ms) = {
            let p = job.shared.progress.lock().unwrap();
            if !p.writing || p.pending_pauses > 0 || p.pending_boundaries > 0 || p.failure.is_some()
            {
                return Err("recording inactive");
            }
            if p.parts != mark.part {
                return Err("recording segment changed");
            }
            let path = p
                .path
                .as_ref()
                .and_then(|p| p.to_str())
                .ok_or("recording history unavailable")?;
            (
                path.to_owned(),
                p.mark_position().ok_or("recording mark expired")?,
            )
        };
        if at_ms
            .checked_sub(mark.seen_ms)
            .is_none_or(|delta| delta > 3000)
        {
            return Err("recording mark expired");
        }
        let mut state = self.marks.lock().unwrap();
        if mark.version != state.version || state.pending() {
            return Err("recording mark changed");
        }
        let (run, part, category) = (mark.run, mark.part, mark.category);
        let receipt = history
            .bookmark(mark, path, at_ms)
            .ok_or("recording history unavailable")?;
        state.version += 1;
        state.last = Some(Last {
            run,
            part,
            at_ms,
            category,
            saved: None,
            receipt,
        });
        Ok(state.version)
    }
}
