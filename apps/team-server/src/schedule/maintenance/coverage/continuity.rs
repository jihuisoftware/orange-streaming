//! Keep each checked show on one logical node for its entire clipped span.
//! All inputs come from the same read-only maintenance snapshot.
use super::{BTreeMap, Report, Suggestion};
use orange_program::team::maintenance::{Continuity, Placement};

#[cfg(test)]
mod tests;

type Span = (i64, i64);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Outcome {
    Found,
    Impossible,
    Limit,
}

struct Job<'a> {
    span: Span,
    choices: Vec<&'a Suggestion>,
    pinned: bool,
    // Disjoint shows may occupy the same node at different times. Each
    // overlapping occupant blocks it independently until that branch unwinds.
    blocked: Vec<u16>,
    available: usize,
    selected: Option<usize>,
}

struct Planner<'a> {
    jobs: Vec<Job<'a>>,
    // Each (show index, candidate index) appears exactly once per node.
    users: BTreeMap<i64, Vec<(usize, usize)>>,
    groups: Vec<Vec<usize>>,
}

impl<'a> Planner<'a> {
    fn new(report: &Report, choices: &'a [Vec<Suggestion>], spans: &[Option<Span>]) -> Self {
        let n = spans.len();
        let mut jobs = Vec::with_capacity(n);
        let mut users = BTreeMap::<i64, Vec<(usize, usize)>>::new();
        let mut order = Vec::new();
        for (i, span) in spans.iter().enumerate() {
            let pin = report.entries[i].suggestion.as_ref().map(|t| t.node);
            let mut eligible = vec![];
            if span.is_some() {
                order.push(i);
                if let Some(id) = pin
                    && let Some(t) = choices[i].iter().find(|t| t.node == id)
                {
                    eligible.push(t);
                }
                // At most n-1 other shows can occupy distinct nodes. An
                // extra candidate beyond the first n cannot change feasibility.
                eligible.extend(
                    choices[i]
                        .iter()
                        .filter(|t| Some(t.node) != pin)
                        .take(n - eligible.len()),
                );
            }
            let available = eligible.len();
            jobs.push(Job {
                span: span.unwrap_or_default(),
                choices: eligible,
                pinned: pin.is_some(),
                blocked: vec![0; available],
                available,
                selected: None,
            });
        }
        // Join shows sharing a candidate during overlapping time. A chain
        // to the previously latest ending user suffices for each node.
        order.sort_by_key(|&i| jobs[i].span.0);
        let mut group: Vec<usize> = (0..n).collect();
        let mut latest = BTreeMap::new();
        for i in order {
            let (start, end) = jobs[i].span;
            for (k, t) in jobs[i].choices.iter().enumerate() {
                users.entry(t.node).or_default().push((i, k));
                let last = latest.entry(t.node).or_insert((i, end));
                if start < last.1 && group[i] != group[last.0] {
                    let (old, new) = (group[i], group[last.0]);
                    for id in &mut group {
                        if *id == old {
                            *id = new;
                        }
                    }
                }
                if end > last.1 {
                    *last = (i, end);
                }
            }
        }
        let mut groups = vec![Vec::new(); n];
        for (i, index) in group.into_iter().enumerate() {
            if spans[i].is_some() {
                groups[index].push(i);
            }
        }
        groups.retain(|g| !g.is_empty());
        groups.sort_by_key(|g| g[0]);
        Self {
            jobs,
            users,
            groups,
        }
    }

    fn occupy(&mut self, i: usize, k: usize, take: bool) {
        let (start, end) = self.jobs[i].span;
        let node = self.jobs[i].choices[k].node;
        self.jobs[i].selected = take.then_some(k);
        for &(j, pos) in &self.users[&node] {
            let other = &mut self.jobs[j];
            if i == j || other.span.0 >= end || other.span.1 <= start {
                continue;
            }
            if take {
                if other.blocked[pos] == 0 {
                    other.available -= 1;
                }
                other.blocked[pos] += 1;
            } else {
                other.blocked[pos] -= 1;
                if other.blocked[pos] == 0 {
                    other.available += 1;
                }
            }
        }
    }

    fn search(&mut self, group: &[usize], fixed: bool, budget: &mut usize) -> Outcome {
        let next = group
            .iter()
            .copied()
            .filter(|&i| self.jobs[i].selected.is_none())
            .min_by_key(|&i| {
                let j = &self.jobs[i];
                if fixed && j.pinned { 0 } else { j.available }
            });
        let Some(i) = next else { return Outcome::Found };
        let job = &self.jobs[i];
        if job.available == 0 {
            return Outcome::Impossible;
        }
        let count = if fixed && job.pinned {
            1
        } else {
            job.choices.len()
        };
        for k in 0..count {
            if self.jobs[i].blocked[k] > 0 {
                continue;
            }
            if *budget == 0 {
                return Outcome::Limit;
            }
            *budget -= 1;
            self.occupy(i, k, true);
            let outcome = self.search(group, fixed, budget);
            if outcome == Outcome::Found {
                return outcome;
            }
            self.occupy(i, k, false);
            if outcome == Outcome::Limit {
                return outcome;
            }
        }
        Outcome::Impossible
    }

    fn solve(mut self, report: &Report, impossible: &[bool], per_show: usize) -> Continuity {
        let mut result = Continuity::default();
        for group in std::mem::take(&mut self.groups) {
            let limit = group.len() * per_show;
            let mut fixed_budget = limit;
            let mut flexible_budget = limit;
            let outcome = if group.iter().any(|&i| impossible[i]) {
                Outcome::Impossible
            } else if group.iter().any(|&i| self.jobs[i].pinned)
                && self.search(&group, true, &mut fixed_budget) == Outcome::Found
            {
                Outcome::Found
            } else {
                self.search(&group, false, &mut flexible_budget)
            };
            let ids = group.iter().map(|&i| report.entries[i].show);
            match outcome {
                Outcome::Found => {
                    for &i in &group {
                        let job = &self.jobs[i];
                        let target =
                            job.choices[job.selected.expect("complete assignment")].clone();
                        result.placements.push(Placement {
                            show: report.entries[i].show,
                            target,
                        });
                    }
                }
                Outcome::Impossible => result.conflicts.push(ids.collect()),
                Outcome::Limit => result.unresolved.extend(ids),
            }
        }
        result
    }
}

pub(super) fn plan(
    report: &Report,
    choices: &[Vec<Suggestion>],
    spans: &[Option<Span>],
    impossible: &[bool],
) -> Continuity {
    // Every try inspects at most 256 rows. Give each independent group its
    // own budget so an inconclusive component cannot starve another.
    Planner::new(report, choices, spans).solve(report, impossible, 64)
}
