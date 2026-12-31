use super::super::{calculate, tests::fixture};
use super::*;
use orange_program::team::maintenance::State::*;

fn assigned(plan: &Continuity) -> BTreeMap<i64, i64> {
    plan.placements
        .iter()
        .map(|p| (p.show, p.target.node))
        .collect()
}

#[test]
fn maintenance_continuity_detects_a_forced_switch_between_clear_windows() {
    let (mut report, choices) = fixture(&[
        (Upcoming, 110, 150, &[2]),
        (Upcoming, 120, 180, &[2, 3]),
        (Upcoming, 150, 190, &[3]),
        (Upcoming, 135, 160, &[4]),
        (Stopping, 100, 200, &[]),
    ]);
    calculate(&mut report, &choices);
    let coverage = report.coverage.unwrap();
    assert!(coverage.gaps.is_empty());
    assert_eq!(coverage.excluded, 1);
    let plan = coverage.continuity.unwrap();
    assert_eq!(plan.conflicts, [vec![10, 11, 12]]);
    assert_eq!(assigned(&plan), BTreeMap::from([(13, 4)]));
    assert!(plan.unresolved.is_empty());
}

#[test]
fn maintenance_continuity_can_change_a_live_suggestion_and_reuse_a_released_node() {
    let (mut report, mut choices) = fixture(&[
        (Sending, 20, 200, &[2, 3]),
        (Upcoming, 145, 200, &[2]),
        (Upcoming, 200, 210, &[2]),
        (Recovery, 10, 145, &[2]),
        (Upcoming, 100 + 86400, 100 + 86500, &[]),
    ]);
    choices[0][1].with_model = true;
    calculate(&mut report, &choices);
    assert_eq!(report.entries[0].suggestion.as_ref().unwrap().node, 2);
    let plan = report
        .coverage
        .as_ref()
        .unwrap()
        .continuity
        .as_ref()
        .unwrap();
    assert_eq!(
        assigned(plan),
        BTreeMap::from([(10, 3), (11, 2), (12, 2), (13, 2)])
    );
    assert!(
        plan.placements
            .iter()
            .any(|p| p.show == 10 && p.target.with_model)
    );
    assert!(plan.conflicts.is_empty() && plan.unresolved.is_empty());
    report.queued_total = 129;
    calculate(&mut report, &choices);
    assert!(report.coverage.is_none());
}

#[test]
fn maintenance_continuity_marks_an_exhausted_group_without_hiding_other_results() {
    let (report, choices) = fixture(&[
        (Upcoming, 100, 170, &[2, 3]),
        (Upcoming, 100, 170, &[2, 4]),
        (Upcoming, 100, 170, &[2, 4]),
        (Upcoming, 100, 170, &[5]),
    ]);
    let spans = [Some((100, 170)); 4];
    let run = |budget| Planner::new(&report, &choices, &spans).solve(&report, &[false; 4], budget);
    let limited = run(1);
    assert_eq!(limited.unresolved, [10, 11, 12]);
    assert!(limited.conflicts.is_empty());
    assert_eq!(assigned(&limited), BTreeMap::from([(13, 5)]));
    let complete = run(64);
    assert_eq!(
        assigned(&complete),
        BTreeMap::from([(10, 3), (11, 2), (12, 4), (13, 5)])
    );
    assert_eq!(run(64), complete);
}

#[test]
fn maintenance_continuity_handles_both_full_pages_with_more_nodes_than_shows() {
    use orange_program::team::maintenance::PER_GROUP;
    let n = 2 * PER_GROUP;
    let candidates: Vec<_> = (2..=n as i64 + 3).collect();
    let mut spec = vec![(Sending, 0, 250, candidates.as_slice()); PER_GROUP];
    spec.extend(vec![(Upcoming, 120, 250, candidates.as_slice()); PER_GROUP]);
    let (mut report, choices) = fixture(&spec);
    calculate(&mut report, &choices);
    let summary = report.coverage.unwrap();
    assert_eq!(summary.peak_demand, n);
    assert!(summary.gaps.is_empty());
    let plan = summary.continuity.unwrap();
    assert!(plan.unresolved.is_empty() && plan.conflicts.is_empty());
    assert_eq!(plan.placements.len(), n);
    assert_eq!(
        plan.placements
            .iter()
            .map(|p| p.target.node)
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        n
    );
    let by_show = assigned(&plan);
    for entry in report.entries.iter().take(PER_GROUP) {
        assert_eq!(
            by_show[&entry.show],
            entry.suggestion.as_ref().unwrap().node
        );
    }
}

// Independent enumeration of complete per-show choices. Do not use the
// service's interval matcher, partition or candidate ordering to decide feasibility.
fn possible(
    i: usize,
    spans: &[Span],
    choices: &[Vec<Suggestion>],
    pins: &[Option<i64>],
    placed: &mut Vec<i64>,
) -> bool {
    if i == spans.len() {
        return true;
    }
    for candidate in &choices[i] {
        let node = candidate.node;
        if pins[i].is_some_and(|id| id != node) {
            continue;
        }
        if placed
            .iter()
            .enumerate()
            .any(|(j, &id)| id == node && spans[i].0 < spans[j].1 && spans[j].0 < spans[i].1)
        {
            continue;
        }
        placed.push(node);
        if possible(i + 1, spans, choices, pins, placed) {
            return true;
        }
        placed.pop();
    }
    false
}

#[test]
fn maintenance_continuity_matches_all_four_show_three_node_graphs_and_respects_feasible_live_pins()
{
    let spans = [(100, 150), (100, 125), (125, 185), (150, 205)];
    let (mut report, mut choices) = fixture(&[
        (Sending, 30, 150, &[]),
        (Recovery, 30, 125, &[]),
        (Upcoming, 125, 185, &[]),
        (Upcoming, 150, 205, &[]),
    ]);
    for mask in 0..4096 {
        for (i, list) in choices.iter_mut().enumerate() {
            *list = (0..3)
                .filter(|k| mask & (1 << (3 * i + k)) != 0)
                .map(|k| Suggestion {
                    node: 2 + k as i64,
                    name: format!("node{k}"),
                    with_model: false,
                })
                .collect();
        }
        calculate(&mut report, &choices);
        let coverage = report.coverage.as_ref().unwrap();
        let plan = coverage.continuity.as_ref().unwrap();
        let map = assigned(plan);
        assert!(plan.unresolved.is_empty(), "{mask}");
        assert_eq!(plan.placements.len(), map.len());
        let mut classified = map
            .keys()
            .copied()
            .chain(plan.conflicts.iter().flatten().copied())
            .collect::<Vec<_>>();
        classified.sort_unstable();
        assert_eq!(classified, [10, 11, 12, 13], "{mask}");
        let expected = possible(0, &spans, &choices, &[None; 4], &mut vec![]);
        assert_eq!(expected, plan.conflicts.is_empty(), "{mask}");
        assert_eq!(expected, map.len() == 4, "{mask}");
        let live = report.entries[0].suggestion.as_ref().map(|s| s.node);
        if expected && possible(0, &spans, &choices, &[live, None, None, None], &mut vec![]) {
            assert_eq!(map.get(&10).copied(), live);
        }
        for (&show, &node) in &map {
            let i = (show - 10) as usize;
            assert!(choices[i].iter().any(|t| t.node == node));
            for (&other, &target) in &map {
                let j = (other - 10) as usize;
                if i != j && spans[i].0 < spans[j].1 && spans[j].0 < spans[i].1 {
                    assert_ne!(node, target, "{mask}");
                }
            }
        }
    }
}
