//! RTMP control replies are transport evidence only. Probe a bounded
//! number of times before treating an unresponsive server as passive.
use std::{
    collections::VecDeque,
    io,
    time::{Duration, Instant},
};
const LIMIT: Duration = Duration::from_secs(8);
const PROBES: usize = 4;
#[derive(Debug)]
pub(super) enum LinkError {
    PeerTimeout,
    Backlog,
    Overrun,
}
impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}
impl std::error::Error for LinkError {}
impl LinkError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::PeerTimeout => "peer_timeout",
            Self::Backlog => "stale_queue",
            Self::Overrun => "queue_overrun",
        }
    }
    pub fn error(self) -> io::Error {
        io::Error::new(io::ErrorKind::TimedOut, self)
    }
}
#[derive(Default)]
pub(super) struct Feedback {
    probes: VecDeque<(u32, Instant)>,
    rtt: Option<Duration>,
    last_pong: Option<Instant>,
    ack: Option<u32>,
    last_ack: Option<Instant>,
    attempts: usize,
}
impl Feedback {
    fn latest(&self) -> Option<Instant> {
        self.last_pong.max(self.last_ack)
    }
    pub fn next_probe(&self, now: Instant) -> io::Result<bool> {
        // Never infer a dead connection solely from an unimplemented
        // ping. An advancing acknowledgement also proves the peer is alive.
        if self.last_pong.is_some()
            && self
                .latest()
                .is_some_and(|last| now.saturating_duration_since(last) >= LIMIT)
        {
            return Err(LinkError::PeerTimeout.error());
        }
        Ok(self.last_pong.is_some() || self.attempts < PROBES)
    }
    pub fn sent(&mut self, stamp: u32, now: Instant) {
        if self.probes.len() >= PROBES {
            self.probes.pop_front();
        }
        self.probes.push_back((stamp, now));
        self.attempts = self.attempts.saturating_add(1);
    }
    pub fn pong(&mut self, stamp: u32, now: Instant) {
        let Some(n) = self.probes.iter().position(|p| p.0 == stamp) else {
            return;
        };
        let age = now.saturating_duration_since(self.probes[n].1);
        self.probes.drain(..=n);
        if age < LIMIT {
            self.rtt = Some(age);
            self.last_pong = Some(now);
        }
    }
    pub fn ack(&mut self, bytes: u32, now: Instant) {
        if self
            .ack
            .is_none_or(|last| bytes != last && bytes.wrapping_sub(last) < 1 << 31)
        {
            self.ack = Some(bytes);
            self.last_ack = Some(now);
        }
    }
    pub fn report(&self, stats: &mut serde_json::Value, now: Instant) {
        if let Some(last) = self.latest() {
            stats["peer_age_ms"] =
                serde_json::json!(now.saturating_duration_since(last).as_millis());
        }
        if self
            .last_pong
            .is_some_and(|t| now.saturating_duration_since(t) < LIMIT)
            && let Some(rtt) = self.rtt
        {
            stats["ping_rtt_ms"] = serde_json::json!(rtt.as_millis());
        }
        stats["peer_mode"] = if self.last_pong.is_some() {
            "ping"
        } else if self.ack.is_some() {
            "ack"
        } else if self.attempts >= PROBES {
            "passive"
        } else {
            "probing"
        }
        .into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_support_is_not_a_network_failure() {
        let t = Instant::now();
        let mut f = Feedback::default();
        for i in 0..4 {
            assert!(f.next_probe(t).unwrap());
            f.sent(i, t);
        }
        f.pong(99, t);
        f.pong(3, t + LIMIT);
        assert!(!f.next_probe(t + Duration::from_secs(86400)).unwrap());
        f.ack(1, t + LIMIT);
        assert!(!f.next_probe(t + Duration::from_secs(86400)).unwrap());
    }
    #[test]
    fn delayed_duplicate_and_out_of_order_pongs_cannot_hide_a_dead_link() {
        let t = Instant::now();
        let mut f = Feedback::default();
        f.sent(15, t);
        f.sent(16, t + Duration::from_secs(1));
        let reply = t + Duration::from_millis(1125);
        f.pong(16, reply);
        let mut stats = serde_json::json!({});
        f.report(&mut stats, reply);
        assert_eq!(stats["ping_rtt_ms"], 125);
        assert_eq!(stats["peer_mode"], "ping");
        f.pong(16, reply + Duration::from_secs(5));
        f.pong(15, reply + Duration::from_secs(6));
        assert!(f.next_probe(reply + LIMIT).is_err());
    }
    #[test]
    fn acknowledgement_must_advance_including_at_wrap() {
        let t = Instant::now();
        let mut f = Feedback::default();
        f.sent(22, t);
        f.pong(22, t);
        f.ack(u32::MAX - 500, t);
        f.ack(30, t + Duration::from_secs(6));
        assert!(f.next_probe(t + LIMIT).unwrap());
        f.ack(30, t + Duration::from_secs(12));
        f.ack(10, t + Duration::from_secs(13));
        assert!(f.next_probe(t + Duration::from_secs(14)).is_err());
    }
}
