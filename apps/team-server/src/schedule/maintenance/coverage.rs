//! Compare overlapping bookings against the same eligible worker snapshot
//! as the live spread plan. No further database reads or reservations.
use super::{BTreeMap, BTreeSet, HORIZON, Report, State, Suggestion};
use orange_program::team::maintenance::{Coverage, Gap};

mod continuity;
#[cfg(test)]
mod tests;

struct Matching<'a> {
    choices: &'a [Vec<Suggestion>],
    order: Vec<usize>,
    owner: BTreeMap<i64, usize>,
    fixed: Vec<bool>,
}

impl<'a> Matching<'a> {
    fn new(choices: &'a [Vec<Suggestion>]) -> Self {
        let mut order: Vec<_> = (0..choices.len()).collect();
        order.sort_by_key(|&i| choices[i].len());
        Self {
            choices,
            order,
            owner: BTreeMap::new(),
            fixed: vec![false; choices.len()],
        }
    }

    // Try to free a node by reassigning its owner. Visit each show at most
    // once per search. A fixed owner blocks its node until its show ends.
    fn place(&mut self, i: usize, seen: &mut [bool]) -> bool {
        if std::mem::replace(&mut seen[i], true) || self.fixed[i] {
            return false;
        }
        for target in &self.choices[i] {
            let id = target.node;
            if self
                .owner
                .get(&id)
                .copied()
                .is_none_or(|other| self.place(other, seen))
            {
                self.owner.insert(id, i);
                return true;
            }
        }
        false
    }

    // Retain surviving assignments between adjacent time windows. The
    // union of failed alternating searches identifies the conflict group,
    // including the owners of scarce nodes but excluding unrelated shows.
    fn fill(&mut self, active: &[bool]) -> Vec<bool> {
        self.owner.retain(|_, i| active[*i]);
        let mut placed = vec![false; active.len()];
        for &i in self.owner.values() {
            placed[i] = true;
        }
        let mut involved = vec![false; active.len()];
        for pos in 0..self.order.len() {
            let i = self.order[pos];
            if active[i] && !placed[i] {
                let mut seen = involved.clone();
                if !self.place(i, &mut seen) {
                    involved = seen;
                }
            }
        }
        involved
    }
}

pub(super) fn assign(choices: &[Vec<Suggestion>], active: &[bool]) -> BTreeMap<i64, usize> {
    let mut live = Matching::new(choices);
    live.fill(active);
    live.owner
}

pub(super) fn calculate(report: &mut Report, choices: &[Vec<Suggestion>]) {
    let now = report.checked_at;
    let end = now.saturating_add(HORIZON);
    let live: Vec<_> = report
        .entries
        .iter()
        .map(|e| e.state == State::Sending)
        .collect();
    let plan = assign(choices, &live);
    for entry in &mut report.entries {
        entry.suggestion = None;
    }
    for (&node, &i) in &plan {
        report.entries[i].suggestion = choices[i].iter().find(|c| c.node == node).cloned();
    }
    if report.truncated() {
        report.coverage = None;
        return;
    }
    let mut result = Coverage::default();
    let mut boundaries = BTreeSet::new();
    let spans: Vec<_> = report
        .entries
        .iter()
        .map(|e| {
            let start = if e.state == State::Sending {
                now
            } else {
                e.starts.max(now)
            };
            let stop = e.ends.min(end);
            if !e.state.checks_workers() || start >= stop {
                result.excluded += 1;
                return None;
            }
            boundaries.extend([start, stop]);
            Some((start, stop))
        })
        .collect();
    let mut impossible = vec![false; choices.len()];
    let mut fixed = Matching::new(choices);
    for &i in plan.values() {
        fixed.fixed[i] = true;
    }
    fixed.owner = plan;
    let mut flexible = Matching::new(choices);
    let edges: Vec<_> = boundaries.into_iter().collect();
    for pair in edges.windows(2) {
        let (starts, ends) = (pair[0], pair[1]);
        let active: Vec<_> = spans
            .iter()
            .map(|span| span.is_some_and(|(a, b)| a <= starts && starts < b))
            .collect();
        let demand = active.iter().filter(|&&v| v).count();
        result.peak_demand = result.peak_demand.max(demand);
        let involved = fixed.fill(&active);
        flexible.fill(&active);
        if flexible.owner.len() < demand {
            // Matching is maximal across independent components. An
            // unmatched active row proves a shortage in its own component.
            let mut unassigned = active.clone();
            for &i in flexible.owner.values() {
                unassigned[i] = false;
            }
            for (flag, missed) in impossible.iter_mut().zip(unassigned) {
                *flag |= missed;
            }
        }
        let missing = demand - fixed.owner.len();
        if missing == 0 {
            continue;
        }
        let without_candidate = active
            .iter()
            .zip(choices)
            .filter(|(on, targets)| **on && targets.is_empty())
            .count();
        let involved = report
            .entries
            .iter()
            .zip(involved)
            .filter_map(|(e, hit)| hit.then_some(e.show))
            .collect();
        result.gaps.push(Gap {
            starts,
            ends,
            demand,
            missing,
            minimum_missing: demand - flexible.owner.len(),
            without_candidate,
            involved,
        });
    }
    result.continuity = Some(continuity::plan(report, choices, &spans, &impossible));
    report.coverage = Some(result);
}
