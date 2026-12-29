//! Read-only impact of draining a team node. Individual transfer checks
//! remain authoritative. Suggestions never allocate slots or change leases.
use super::{Api, DB, Row, Transaction, clock, preflight};
use orange_program::team::{
    maintenance::{Entry, HORIZON, PER_GROUP, Report, State, Suggestion},
    preflight::ModelState,
};
use std::collections::{BTreeMap, BTreeSet};
#[cfg(test)]
mod tests;

fn classify(row: &Row, node: i64, pending: Option<i64>, now: i64) -> State {
    if pending == Some(node) {
        return State::Incoming;
    }
    match row.get::<_, &str>("state") {
        "queued" if row.get::<_, i32>("attempts") > 0 => State::Recovery,
        "queued" => State::Upcoming,
        "stopping" => State::Stopping,
        _ if !row.get::<_, bool>("live") => State::Unreachable,
        "starting" => State::Starting,
        _ if row.get::<_, i64>("ends") <= now => State::Stopping,
        _ if pending.is_some() => State::Leaving,
        _ if !row.get::<_, bool>("modern") || !row.get::<_, bool>("transfer_ready") => {
            State::Unsupported
        }
        _ => State::Sending,
    }
}

fn options(
    entry: &mut Entry,
    owner: i64,
    busy: &BTreeSet<i64>,
    candidates: Vec<preflight::Candidate>,
) -> Vec<Suggestion> {
    let mut targets = BTreeMap::new();
    let transfer = entry.state == State::Sending;
    for c in candidates {
        let worker = &c.worker;
        if worker.node == owner {
            continue;
        }
        for &o in &worker.obstacles {
            if !entry.obstacles.contains(&o) {
                entry.obstacles.push(o);
            }
        }
        if c.runner.is_none() || !worker.obstacles.is_empty() {
            continue;
        }
        if transfer && !c.transfer_target(owner) {
            entry.old_worker = true;
            continue;
        }
        if busy.contains(&worker.node) {
            entry.pending_target = true;
            continue;
        }
        let target = targets.entry(worker.node).or_insert_with(|| Suggestion {
            node: worker.node,
            name: worker.name.clone(),
            with_model: false,
        });
        target.with_model |= worker.model == Some(ModelState::Present);
    }
    let mut list: Vec<_> = targets.into_values().collect();
    entry.alternatives = list.len();
    if let Some(n) = &mut entry.with_model {
        *n = list.iter().filter(|t| t.with_model).count();
    }
    list.sort_by_key(|t| (!t.with_model, t.node));
    list
}

// Use one alternate node per live show, including on a multi-slot machine.
// An augmenting path can move an earlier suggestion so a constrained show
// does not lose its only choice. This is a spread plan, not a slot estimate.
fn assign(choices: &[Vec<Suggestion>]) -> BTreeMap<i64, usize> {
    fn place(
        i: usize,
        choices: &[Vec<Suggestion>],
        assigned: &mut BTreeMap<i64, usize>,
        seen: &mut BTreeSet<i64>,
    ) -> bool {
        for candidate in &choices[i] {
            let id = candidate.node;
            if !seen.insert(id) {
                continue;
            }
            if assigned
                .get(&id)
                .copied()
                .is_none_or(|other| place(other, choices, assigned, seen))
            {
                assigned.insert(id, i);
                return true;
            }
        }
        false
    }
    let mut order: Vec<_> = (0..choices.len())
        .filter(|&i| !choices[i].is_empty())
        .collect();
    order.sort_by_key(|&i| choices[i].len());
    let mut assignments = BTreeMap::new();
    for i in order {
        place(i, choices, &mut assignments, &mut BTreeSet::new());
    }
    assignments
}

pub(crate) async fn inspect(
    tx: &Transaction<'_>,
    team: i64,
    room: i64,
    node: i64,
    revision: i64,
) -> Api<Report> {
    let draining = crate::nodes::policy(tx, team, room, node, revision).await?;
    let now = clock(tx).await?;
    // Exclude known transfer destinations in this team. Another tenant's
    // bookings and planned moves must never be enumerated in this report.
    let pending:BTreeMap<i64,i64>=tx.query(
        "SELECT t.schedule,t.target FROM os_node_transfers t
          JOIN os_schedules s ON s.team=t.team AND s.id=t.schedule AND s.attempts=t.generation
          WHERE t.team=$1 AND s.ends>$2 AND (
            (s.state='sending' AND os_publisher_live(s.heartbeat,s.granted_at)
             AND (t.phase='releasing' OR
               (t.phase IN ('waiting','ready') AND t.requested_at>transaction_timestamp()-interval '15 seconds')))
            OR (s.state='queued' AND t.phase='released' AND t.released_at>transaction_timestamp()-interval '3 seconds'))",
        &[&team,&now]).await.map_err(|_|DB)?.into_iter().map(|r|(r.get(0),r.get(1))).collect();
    let incoming: Vec<_> = pending
        .iter()
        .filter_map(|(&s, &target)| (target == node).then_some(s))
        .collect();
    let busy = pending.values().copied().collect();
    let rows = tx
        .query(
            include_str!("maintenance.sql"),
            &[
                &team,
                &node,
                &incoming,
                &now,
                &(now + HORIZON),
                &(PER_GROUP as i64),
            ],
        )
        .await
        .map_err(|_| DB)?;
    let mut report = Report {
        room,
        node,
        revision,
        draining,
        checked_at: now,
        active_total: 0,
        queued_total: 0,
        entries: vec![],
    };
    let mut requirements = Vec::new();
    let mut positions = Vec::new();
    for row in &rows {
        if row.get("queued") {
            report.queued_total = row.get("total");
        } else {
            report.active_total = row.get("total");
        }
        let show = row.get("id");
        let state = classify(row, node, pending.get(&show).copied(), now);
        if state.checks_workers() {
            positions.push(report.entries.len());
            let speech = !row.get::<_, &str>("opening").trim().is_empty() || row.get("has_items");
            requirements.push(preflight::frozen_requirements(row, speech));
        }
        report.entries.push(Entry {
            show,
            state,
            room: row.get("room"),
            route: row.get("route"),
            generation: row.get("attempts"),
            starts: row.get("starts"),
            ends: row.get("ends"),
            alternatives: 0,
            with_model: row.get::<_, Option<&str>>("preferred_model").map(|_| 0),
            obstacles: vec![],
            pending_target: false,
            old_worker: false,
            suggestion: None,
        });
    }
    let batches = preflight::batch(tx, &requirements, now)
        .await
        .map_err(|_| DB)?;
    let mut choices = vec![vec![]; rows.len()];
    for (i, workers) in positions.into_iter().zip(batches) {
        let entry = &mut report.entries[i];
        let targets = options(entry, node, &busy, workers);
        if entry.state == State::Sending {
            choices[i] = targets;
        }
    }
    for (target, i) in assign(&choices) {
        report.entries[i].suggestion = choices[i].iter().find(|c| c.node == target).cloned();
    }
    Ok(report)
}
