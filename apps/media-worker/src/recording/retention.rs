//! The worker owns all file identities. Taking an offer and picking the
//! next file to expire are mutually exclusive under the progress lock.
use super::Recorder;
use orange_program::recording::retention::{Candidate, Keep, Status};
use std::{collections::BTreeMap, path::PathBuf, sync::mpsc};

#[derive(Default)]
pub(super) struct State {
    available: BTreeMap<u32, (PathBuf, Candidate)>,
    kept: u32,
    last: Option<u32>,
    replies: Vec<mpsc::Receiver<bool>>,
    unconfirmed: u32,
}

impl State {
    // A storage fault closes the retention window. Existing files on the
    // affected volume must never be removed to make room on the new one.
    pub(super) fn leave_volume(&mut self) {
        self.available.clear();
    }
    pub fn open(&mut self, part: u32, path: PathBuf) {
        self.available.insert(
            part,
            (
                path,
                Candidate {
                    part,
                    duration_ms: 0,
                    closed: false,
                },
            ),
        );
    }
    pub fn update(&mut self, part: u32, ms: u32) {
        if let Some((_, v)) = self.available.get_mut(&part) {
            v.duration_ms = u64::from(ms);
        }
    }
    fn poll(&mut self) {
        self.replies.retain(|rx| match rx.try_recv() {
            Ok(true) => false,
            Err(mpsc::TryRecvError::Empty) => true,
            _ => {
                self.unconfirmed += 1;
                false
            }
        });
    }
    pub fn status(&mut self, live: bool) -> Status {
        self.poll();
        Status {
            count: self.kept,
            last: self.last,
            pending: self.replies.len(),
            unconfirmed: self.unconfirmed,
            candidates: if live {
                self.available.values().rev().map(|(_, v)| *v).collect()
            } else {
                vec![]
            },
        }
    }

    // Return a snapshot for releasing protected handles outside the lock.
    // Only the single selected victim may be passed to the OS delete call.
    pub fn seal(&mut self, part: u32, eligible: bool, limit: u16) -> (Vec<u32>, Option<u32>) {
        if !eligible {
            self.available.remove(&part);
        } else if let Some((_, entry)) = self.available.get_mut(&part) {
            entry.closed = true;
        }
        let mut closed = self
            .available
            .values()
            .filter_map(|(_, v)| v.closed.then_some(v.part))
            .collect::<Vec<_>>();
        let victim = if closed.len() > usize::from(limit) {
            let victim = closed.remove(0);
            self.available.remove(&victim);
            Some(victim)
        } else {
            None
        };
        (closed, victim)
    }

    fn keep(
        &mut self,
        edit: Keep,
        history: Option<&orange_sessions::Reporter>,
    ) -> Result<(), &'static str> {
        let (path, _) = self
            .available
            .remove(&edit.part)
            .ok_or("recording part unavailable")?;
        self.kept += 1;
        self.last = Some(edit.part);
        self.poll();
        // Protect immediately. A slow or failed journal cannot re-arm expiry.
        let receipt = history
            .filter(|_| self.replies.len() < 102)
            .and_then(|h| h.kept(edit, path.to_string_lossy().into_owned()));
        match receipt {
            Some(rx) => self.replies.push(rx),
            None => self.unconfirmed += 1,
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

impl Recorder {
    pub fn keep(&self, edit: Keep) -> Result<(), &'static str> {
        if !edit.valid() {
            return Err("invalid recording part");
        }
        let guard = self.command_job(Some(edit.run))?;
        let job = guard
            .as_ref()
            .filter(|j| {
                j.spec.keep_recent == Some(edit.limit) && j.tx.is_some() && !j.thread.is_finished()
            })
            .ok_or("recording inactive")?;
        let mut p = job.shared.progress.lock().unwrap();
        if p.failure.is_some() {
            return Err("recording inactive");
        }
        p.retention.keep(edit, job.shared.history.as_ref())?;
        drop(p);
        job.shared.event("recording_kept");
        Ok(())
    }
}
