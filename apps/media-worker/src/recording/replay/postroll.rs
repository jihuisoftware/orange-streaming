//! Save one cut around a trigger. The selected cache duration stays the
//! upper bound. The writer is started at approval, never by packet admission.
use super::{Buffer, Cut, MAX_BYTES, MAX_PACKETS, Packet, RecordingTail, Value, WAIT, json};
use orange_sessions::clips::POST_ROLL;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::Instant;

#[cfg(test)]
mod tests;

pub(super) const CANCELLED: &str = "已取消延后保存，回放缓存继续更新。";
pub(super) const INTERRUPTED: &str = "录制或缓存已中断，未保存等待中的回放。";
const FULL: &str = "片段超过回放缓存上限，未保存。请缩短回放时长。";
const GAP: &str = "后续音视频不连续，未保存本次回放。";

pub(super) enum Export {
    Now(Box<Cut>),
    After(Receiver<Cut>),
}
impl Export {
    pub(super) fn receive(self) -> Option<Cut> {
        match self {
            Self::Now(cut) => Some(*cut),
            Self::After(rx) => rx.recv().ok(),
        }
    }
}

pub(super) struct Plan {
    cut: Cut,
    send: SyncSender<Cut>,
    anchor: u32,
    before_ms: u32,
    after_ms: u32,
    // For packet relays the last video reference may arrive before the
    // AAC that covers it. Freeze the video end while the audio catches up.
    audio_until: Option<u32>,
}

impl Plan {
    pub(super) fn new(mut cut: Cut, seconds: u32) -> Result<(Self, Receiver<Cut>), &'static str> {
        if !POST_ROLL.contains(&seconds) || seconds >= cut.seconds {
            return Err(WAIT);
        }
        cut.window.trim((cut.seconds - seconds) * 1000);
        if !cut.window.ready() {
            return Err(WAIT);
        }
        let anchor = cut.window.video.back().ok_or(WAIT)?.ts;
        let before_ms = cut.window.span();
        let (send, rx) = mpsc::sync_channel(1);
        Ok((
            Self {
                cut,
                send,
                anchor,
                before_ms,
                after_ms: seconds * 1000,
                audio_until: None,
            },
            rx,
        ))
    }
    fn remaining(&self) -> u32 {
        let elapsed = self
            .cut
            .window
            .video
            .back()
            .map_or(0, |v| v.ts.wrapping_sub(self.anchor));
        self.after_ms.saturating_sub(elapsed)
    }
    pub(super) fn status(&self) -> Value {
        json!({"before_ms":self.before_ms,"after_ms":self.after_ms,
            "remaining_ms":self.remaining(),"waiting_audio":self.audio_until.is_some()})
    }
    // The live buffer already checked headers and per-track continuity.
    // Never evict the moment requested to make room for later content.
    fn accept(
        &mut self,
        packet: Packet,
        video: bool,
        tail: &RecordingTail,
    ) -> Result<bool, &'static str> {
        let w = &mut self.cut.window;
        if video && self.audio_until.is_some() {
            if packet.ts.wrapping_sub(self.anchor) > self.after_ms + super::GAP {
                return Err(GAP);
            }
            return Ok(false);
        }
        if w.len() >= MAX_PACKETS || packet.data.len() > MAX_BYTES.saturating_sub(w.bytes) {
            return Err(FULL);
        }
        w.bytes += packet.data.len();
        if video {
            let elapsed = packet.ts.wrapping_sub(self.anchor);
            if elapsed > self.after_ms + 500 {
                return Err(GAP);
            }
            if elapsed >= self.after_ms {
                if self.cut.spec.canvas.is_some() {
                    self.cut.tail = tail.clone();
                } else {
                    let previous = w.video.back().ok_or(GAP)?.ts;
                    self.audio_until =
                        Some(packet.ts.wrapping_add(packet.ts.wrapping_sub(previous)));
                }
            }
            w.video.push_back(packet);
            w.recent = Some(Instant::now());
        } else {
            w.audio.push_back(packet);
        }
        if let Some(end) = self.audio_until {
            return Ok(w
                .audio
                .back()
                .is_some_and(|a| a.ts.wrapping_sub(end) as i32 >= 0));
        }
        Ok(self.remaining() == 0)
    }
}

impl Buffer {
    pub(super) fn abandon(&mut self, reason: &'static str) -> bool {
        if self.postroll.take().is_none() {
            return false;
        }
        self.notice = Some(reason);
        true
    }

    pub(super) fn extend_cut(&mut self, packet: Packet, video: bool, tail: &RecordingTail) {
        let Some(plan) = &mut self.postroll else {
            return;
        };
        match plan.accept(packet, video, tail) {
            Ok(false) => return,
            Ok(true) => {
                let plan = self.postroll.take().unwrap();
                if plan.send.try_send(plan.cut).is_err() {
                    self.notice = Some(INTERRUPTED);
                }
            }
            Err(reason) => {
                self.abandon(reason);
            }
        }
        self.revision += 1;
    }
}
