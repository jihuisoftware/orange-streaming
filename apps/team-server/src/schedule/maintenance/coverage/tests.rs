use super::*;
use orange_program::team::maintenance::{Entry, PER_GROUP};

pub(super) fn fixture(input: &[(State, i64, i64, &[i64])]) -> (Report, Vec<Vec<Suggestion>>) {
    let mut report = Report {
        room: 1,
        node: 1,
        revision: 1,
        draining: false,
        checked_at: 100,
        active_total: 0,
        queued_total: 0,
        entries: vec![],
        coverage: None,
    };
    let mut edges = vec![];
    for (i, &(state, starts, ends, nodes)) in input.iter().enumerate() {
        if matches!(state, State::Recovery | State::Upcoming) {
            report.queued_total += 1;
        } else {
            report.active_total += 1;
        }
        edges.push(
            nodes
                .iter()
                .map(|&node| Suggestion {
                    node,
                    name: node.to_string(),
                    with_model: false,
                })
                .collect(),
        );
        report.entries.push(Entry {
            show: 10 + i as i64,
            room: 1,
            route: 1,
            starts,
            ends,
            generation: 0,
            state,
            alternatives: nodes.len(),
            with_model: None,
            suggestion: None,
            obstacles: vec![],
            old_worker: false,
            pending_target: false,
        });
    }
    (report, edges)
}

#[test]
fn maintenance_overlap_keeps_live_advice_and_identifies_only_contending_shows() {
    use State::*;
    let (mut r, c) = fixture(&[
        (Sending, 50, 180, &[2, 3]),
        (Upcoming, 140, 220, &[2]),
        (Upcoming, 140, 180, &[4]),
        (Upcoming, 160, 180, &[]),
        (Upcoming, 180, 230, &[3]),
        (Stopping, 100, 300, &[]),
    ]);
    calculate(&mut r, &c);
    assert_eq!(r.entries[0].suggestion.as_ref().unwrap().node, 2);
    assert!(r.entries.iter().skip(1).all(|e| e.suggestion.is_none()));
    let plan = r.coverage.unwrap();
    assert_eq!((plan.peak_demand, plan.excluded), (4, 1));
    assert_eq!(
        plan.gaps,
        [
            Gap {
                starts: 140,
                ends: 160,
                demand: 3,
                missing: 1,
                minimum_missing: 0,
                without_candidate: 0,
                involved: vec![10, 11]
            },
            Gap {
                starts: 160,
                ends: 180,
                demand: 4,
                missing: 2,
                minimum_missing: 1,
                without_candidate: 1,
                involved: vec![10, 11, 13]
            },
        ]
    );
}

#[test]
fn maintenance_overlap_clips_recovery_and_reuses_nodes_at_exact_end_times() {
    use State::*;
    let end = 100 + HORIZON;
    let (mut r, c) = fixture(&[
        (Recovery, 0, 130, &[2]),
        (Upcoming, 30, 120, &[2]),
        (Upcoming, 130, 170, &[2]),
        (Upcoming, 170, 190, &[2]),
        (Upcoming, end - 30, end + 100, &[]),
        (Upcoming, end, end + 100, &[2]),
    ]);
    calculate(&mut r, &c);
    let plan = r.coverage.take().unwrap();
    assert_eq!(plan.gaps.len(), 2);
    assert_eq!(
        plan.gaps[0],
        Gap {
            starts: 100,
            ends: 120,
            demand: 2,
            missing: 1,
            minimum_missing: 1,
            without_candidate: 0,
            involved: vec![10, 11]
        }
    );
    assert_eq!((plan.gaps[1].starts, plan.gaps[1].ends), (end - 30, end));
    assert_eq!(plan.gaps[1].involved, [14]);
    r.queued_total = PER_GROUP as i64 + 1;
    calculate(&mut r, &c);
    assert!(r.coverage.is_none());
    assert!(serde_json::to_value(&r).unwrap().get("coverage").is_none());
}

fn best(
    choices: &[Vec<Suggestion>],
    pins: &[Option<i64>],
    active: &[bool],
    index: usize,
    used: u32,
) -> usize {
    if index == choices.len() {
        return used.count_ones() as usize;
    }
    if !active[index] {
        return best(choices, pins, active, index + 1, used);
    }
    if let Some(node) = pins[index] {
        return if used & (1 << node) != 0 {
            0
        } else {
            best(choices, pins, active, index + 1, used | (1 << node))
        };
    }
    let mut n = best(choices, pins, active, index + 1, used);
    for node in &choices[index] {
        if used & (1 << node.node) == 0 {
            n = n.max(best(
                choices,
                pins,
                active,
                index + 1,
                used | (1 << node.node),
            ));
        }
    }
    n
}

#[test]
fn maintenance_overlap_all_four_show_graphs_match_independent_enumeration() {
    use State::*;
    let (mut r, mut edges) = fixture(&[
        (Sending, 80, 130, &[]),
        (Sending, 80, 150, &[]),
        (Recovery, 50, 160, &[]),
        (Upcoming, 110, 170, &[]),
    ]);
    for bits in 0..4096 {
        for (i, list) in edges.iter_mut().enumerate() {
            list.clear();
            for n in 0..3 {
                if bits & (1 << (i * 3 + n)) != 0 {
                    list.push(Suggestion {
                        node: n as i64 + 2,
                        name: String::new(),
                        with_model: false,
                    });
                }
            }
        }
        for e in &mut r.entries {
            e.suggestion = None;
        }
        calculate(&mut r, &edges);
        let pins: Vec<_> = r
            .entries
            .iter()
            .map(|e| e.suggestion.as_ref().map(|s| s.node))
            .collect();
        let plan = r.coverage.as_ref().unwrap();
        for start in [100, 110, 130, 150, 160] {
            let active: Vec<_> = r
                .entries
                .iter()
                .map(|e| e.starts <= start && start < e.ends)
                .collect();
            let n = active.iter().filter(|&&on| on).count();
            let fixed = best(&edges, &pins, &active, 0, 0);
            let flexible = best(&edges, &[None; 4], &active, 0, 0);
            let gap = plan.gaps.iter().find(|g| g.starts == start);
            assert_eq!(gap.map_or(0, |g| g.missing), n - fixed, "{bits} at {start}");
            assert_eq!(
                gap.map_or(0, |g| g.minimum_missing),
                n - flexible,
                "{bits} at {start}"
            );
            if let Some(gap) = gap {
                assert!(gap.involved.len() >= gap.missing);
                assert!(gap.involved.iter().all(|id| active[(id - 10) as usize]));
            }
        }
    }
}

#[test]
#[ignore = "optimized timing and response size at both maintenance page limits"]
fn maintenance_overlap_bounded_dense_snapshot() {
    let nodes: Vec<_> = (1..=PER_GROUP as i64).collect();
    let mut spec = vec![];
    for i in 0..PER_GROUP as i64 {
        spec.push((State::Sending, 0, 600 + i, nodes.as_slice()));
        spec.push((State::Upcoming, 101 + i, 900 + i, nodes.as_slice()));
    }
    let (mut r, c) = fixture(&spec);
    for (i, e) in r.entries.iter_mut().enumerate() {
        e.show = i64::MAX - i as i64;
    }
    let started = std::time::Instant::now();
    calculate(&mut r, &c);
    let micros = started.elapsed().as_micros();
    let plan = r.coverage.as_ref().unwrap();
    assert_eq!(plan.peak_demand, 2 * PER_GROUP);
    assert_eq!(plan.gaps.len(), 2 * PER_GROUP - 1);
    let worst = plan.gaps.iter().max_by_key(|g| g.missing).unwrap();
    assert_eq!(
        (worst.missing, worst.minimum_missing, worst.involved.len()),
        (PER_GROUP, PER_GROUP, PER_GROUP * 2)
    );
    let bytes = serde_json::to_vec(&r).unwrap().len();
    assert!(bytes < 4 * 1024 * 1024);
    println!(
        "Dense overlap evidence {}",
        serde_json::json!({"shows":r.entries.len(),"candidates":nodes.len(),"windows":plan.gaps.len(),"response_bytes":bytes,"analysis_us":micros,"maximum_missing":worst.missing})
    );
}
