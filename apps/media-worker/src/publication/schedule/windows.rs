//! A destination belongs to at most one pending action or start/stop pair.
//! IDs stay stable through a pair. The controller revision changes at each edge.
use super::*;

pub(super) fn cutoff(
    action: Action,
    at: Trigger,
    until: Option<Trigger>,
) -> Result<Option<Deadline>, &'static str> {
    let Some(end) = until else { return Ok(None) };
    if action != Action::Enable || !orange_program::end_timer::publication::valid_window(at, end) {
        return Err("invalid publication window");
    }
    Deadline::arm(end).map_err(|_| "invalid publication window")
}

impl Pending {
    pub(super) fn into_stop(self) -> Option<Self> {
        let deadline = self.cutoff?;
        let start = self.event.at;
        let end = self.event.paired_at?;
        Some(Self {
            deadline,
            context: None,
            cutoff: None,
            event: Event {
                action: Action::Stop,
                at: end,
                paired_at: Some(start),
                phase: Phase::Armed,
                applied_unix_ms: None,
                ..self.event
            },
        })
    }
    pub(super) fn cancelled_by(&self, enabled: &[bool]) -> bool {
        self.event.action == Action::Enable
            || self.event.numbers.iter().all(|&n| !enabled[n as usize - 1])
    }
}

impl State {
    pub(in crate::publication) fn last(&self) -> Option<&Event> {
        self.last.as_ref()
    }
    pub(in crate::publication) fn schedules(&self) -> Vec<Value> {
        let mut ordered = self.pending.iter().collect::<Vec<_>>();
        ordered.sort_by_key(|p| {
            (
                p.event.at.target_ms(),
                p.event.action == Action::Enable,
                p.event.revision,
            )
        });
        ordered
            .into_iter()
            .map(|plan| json!({"event":plan.event,"remaining_ms":plan.deadline.remaining()}))
            .collect()
    }
    pub(in crate::publication) fn armed(&self) -> bool {
        !self.pending.is_empty()
    }
    pub(super) fn reserved(&self, numbers: &[u8]) -> bool {
        self.pending
            .iter()
            .any(|plan| numbers.iter().any(|n| plan.event.numbers.contains(n)))
    }
    pub(super) fn find(&self, id: Option<u64>, stop_now: bool) -> Result<usize, &'static str> {
        // A legacy client can revoke one unambiguous future action.
        // It cannot revoke the cutoff of a running window.
        self.pending
            .iter()
            .position(|p| {
                let selected = match id {
                    Some(id) => id == p.event.revision,
                    None => self.pending.len() == 1 && !p.event.window_stop(),
                };
                selected && stop_now == p.event.window_stop()
            })
            .ok_or(CHANGED)
    }

    pub(super) fn complete(&mut self, index: usize, phase: Phase, at: Option<u64>) {
        let mut plan = self.pending.remove(index);
        plan.event.phase = phase;
        plan.event.applied_unix_ms = at;
        monitor::report(json!({"publication_schedule_event":plan.event}));
        self.last = Some(plan.event.clone());
        // The cutoff was prepared at approval. Never re-resolve it after an
        // activation, or let retries and controller loss stretch the window.
        if phase == Phase::Applied
            && let Some(stop) = plan.into_stop()
        {
            monitor::report(json!({"publication_schedule_event":stop.event}));
            self.pending.push(stop);
        }
    }
    pub(in crate::publication) fn manual(&mut self, enabled: &[bool]) {
        for i in (0..self.pending.len()).rev() {
            let plan = &self.pending[i];
            if plan.cancelled_by(enabled) {
                let phase = if plan.event.window_stop() {
                    Phase::StoppedEarly
                } else {
                    Phase::Cancelled
                };
                self.complete(i, phase, None);
            }
        }
    }
}
