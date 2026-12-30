use super::coverage::assign;
use super::*;
fn targets(ids: &[i64]) -> Vec<Suggestion> {
    ids.iter()
        .map(|&node| Suggestion {
            node,
            name: format!("n{node}"),
            with_model: false,
        })
        .collect()
}

#[test]
fn spread_uses_augmenting_paths_and_never_counts_processes_as_nodes() {
    let edges = [targets(&[1, 2]), targets(&[2, 3]), targets(&[1, 2]), vec![]];
    let plan = assign(&edges, &[true; 4]);
    assert_eq!(plan.len(), 3);
    assert_eq!(plan.values().copied().collect::<BTreeSet<_>>().len(), 3);
    for (&node, &index) in &plan {
        assert!(edges[index].iter().any(|t| t.node == node));
    }
    let shared = [targets(&[8]), targets(&[8])];
    assert_eq!(assign(&shared, &[true; 2]), BTreeMap::from([(8, 0)]));
}

#[test]
fn all_small_candidate_graphs_match_the_exhaustive_coverage_count() {
    for mask in 0..512 {
        let edges: Vec<_> = (0..3)
            .map(|i| {
                targets(
                    &(1..=3)
                        .filter(|j| mask & (1 << (i * 3 + j - 1)) != 0)
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        let mut best = 0;
        for a in 0..=3 {
            for b in 0..=3 {
                for c in 0..=3 {
                    let chosen = [a, b, c];
                    let unique: BTreeSet<_> = chosen.iter().copied().filter(|&v| v != 0).collect();
                    if chosen
                        .iter()
                        .enumerate()
                        .all(|(i, &id)| id == 0 || edges[i].iter().any(|e| e.node == id))
                    {
                        best = best.max(unique.len());
                    }
                }
            }
        }
        assert_eq!(assign(&edges, &[true; 3]).len(), best, "mask {mask}");
    }
}
