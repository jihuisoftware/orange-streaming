use super::*;
use std::io::Cursor;

// Only the server's closed numeric and enum fields are valid. Each helper
// starts with a valid row so every invalid example isolates one change.
fn incident(id: u64, opened: u64, end: Option<u64>) -> Vec<String> {
    let mut v="1,9,17,45,1000,9000,2,2,7000,6700,1,7000,1,1,1,1,44,1,delivery,1000,1200,recovered,,,200,,2,3,4,0".split(',').map(String::from).collect::<Vec<_>>();
    v[14] = id.to_string();
    v[19] = opened.to_string();
    v[20] = end.map(|e| e.to_string()).unwrap_or_default();
    if end.is_none() {
        v[21].clear();
    }
    v[24] = (end.unwrap_or(7000) - opened).to_string();
    v
}
fn snapshot(mut rows: Vec<Vec<String>>) -> Vec<u8> {
    let mut s = format!("\u{feff}{HEADER}\r\n");
    let total = rows.len().to_string();
    for (i, r) in rows.iter_mut().enumerate() {
        r[12] = total.clone();
        r[13] = (i + 1).to_string();
        s.push_str(&r.join(","));
        s.push_str("\r\n");
    }
    s.into_bytes()
}

#[test]
fn overlapping_reports_count_only_the_union_and_allow_late_acknowledgement() {
    let mut rows = vec![
        incident(8, 1000, Some(2500)),
        incident(1, 2000, Some(5000)),
        incident(2, 2200, Some(3200)),
        incident(3, 4000, Some(5200)),
        incident(9, 6000, None),
    ];
    let a = &mut rows[0];
    a[15] = "0".into();
    a[16].clear();
    a[17].clear();
    a[18] = "late_start".into();
    a[22] = "3300".into();
    a[23] = "12".into();
    a[25] = "2300".into();
    for x in &mut a[26..] {
        x.clear();
    }
    rows[2][17] = "2".into();
    rows[1][18] = "no_audio".into();
    rows[2][18] = "no_video".into();
    rows[3][18] = "lost_node".into();
    rows[3][17].clear();
    rows[3][21] = "replaced".into();
    for x in &mut rows[3][26..] {
        x.clear();
    }
    rows[4][15] = "2".into();
    rows[4][16] = "78".into();
    let bytes = snapshot(rows);
    let r = scan_for(bytes.as_slice(), Some(2)).unwrap();
    let s = &r.summary;
    assert_eq!((s.open, s.recovered, s.replaced, s.ended), (1, 3, 1, 0));
    assert_eq!((s.union_ms, s.sum_ms, s.longest_ms), (5200, 7700, 3000));
    assert_eq!(s.max_response_ms, Some(2300));
    assert_eq!((s.unacknowledged, s.affected_lanes), (4, 3));
    assert_eq!(r.focus, Some(2));
    assert_eq!(r.bins.iter().map(|b| b.covered_ms).sum::<u64>(), 5200);
    assert_eq!(r.bins.iter().map(|b| b.opened).sum::<u64>(), 5);
    let list = r.read_page(Cursor::new(&bytes), 0).unwrap();
    assert_eq!(list[2].id, 2);
    assert!(list[0].ack_ms > list[0].closed_ms);
}

#[test]
fn sparse_index_reads_every_page_and_detects_truncation() {
    let rows = (0..97)
        .map(|i| incident(i + 1, 1000 + i * 60, Some(1120 + i * 60)))
        .collect();
    let bytes = snapshot(rows);
    let r = scan_for(bytes.as_slice(), Some(79)).unwrap();
    assert_eq!(r.pages(), 4);
    assert_eq!(r.focus, Some(78));
    let mut ids = vec![];
    for page in 0..4 {
        ids.extend(
            r.read_page(Cursor::new(&bytes), page)
                .unwrap()
                .into_iter()
                .map(|v| v.id),
        );
    }
    assert_eq!(ids, (1..=97).collect::<Vec<_>>());
    assert_eq!(r.summary.union_ms, 5880);
    assert!(r.read_page(Cursor::new(&bytes), 4).is_err());
    assert!(scan(&bytes[..bytes.len() - 1]).is_err());
    let cut = bytes[..bytes.len() - 2]
        .iter()
        .rposition(|v| *v == b'\n')
        .unwrap();
    assert!(scan(&bytes[..=cut]).is_err());
    assert!(r.read_page(Cursor::new(&bytes[..=cut]), 3).is_err());
}

#[test]
fn mismatched_facts_are_rejected_before_a_summary_can_be_shown() {
    for (i, value) in [
        (0, "2"),
        (1, "10"),
        (2, "25"),
        (3, "41"),
        (4, "9000"),
        (5, "100"),
        (6, "1"),
        (7, "77"),
        (8, "7001"),
        (9, "7200"),
        (10, "2"),
        (11, "7001"),
        (14, "1"),
        (15, "3"),
        (16, "43"),
        (17, "3"),
        (18, "=1+1"),
        (19, "1099"),
        (20, "200"),
        (21, ""),
        (21, "invalid"),
        (22, "1200"),
        (23, "73"),
        (24, "214"),
        (25, "37"),
        (26, "0"),
        (27, "33"),
        (28, "-8"),
        (29, "11"),
    ] {
        let mut second = incident(2, 1500, Some(1800));
        second[i] = value.into();
        let bytes = snapshot(vec![incident(1, 1000, Some(1500)), second]);
        assert!(scan(bytes.as_slice()).is_err(), "accepted alteration {i}");
    }
    let mut earlier = incident(2, 1300, Some(1800));
    earlier[22] = "1200".into();
    earlier[23] = "8".into();
    earlier[25] = "100".into();
    assert!(scan(snapshot(vec![earlier]).as_slice()).is_err());
    assert!(
        scan(snapshot(vec![incident(2, 1150, None), incident(3, 1000, None)]).as_slice()).is_err()
    );
    assert!(scan(format!("{HEADER}\n{}\n", "8".repeat(2000)).as_bytes()).is_err());
}

#[test]
fn empty_snapshot_has_one_scope_row_and_terminal_points_contribute_no_time() {
    let empty = format!(
        "{HEADER}\n1,9,17,45,1000,9000,0,2,7000,,0,7000,0,0{}\n",
        ",".repeat(16)
    );
    let report = scan(empty.as_bytes()).unwrap();
    assert_eq!(report.pages(), 0);
    assert_eq!(report.summary.scope.alerts, 0);
    assert!(!report.summary.scope.sampler_fresh());
    assert!(scan(format!("{HEADER}\n").as_bytes()).is_err());
    let mut point = incident(5, 7000, Some(7000));
    point[18] = "missed".into();
    point[21] = "ended".into();
    point[17].clear();
    for v in &mut point[26..] {
        v.clear();
    }
    let r = scan(snapshot(vec![point]).as_slice()).unwrap();
    assert_eq!(
        (r.summary.ended, r.summary.union_ms, r.bins[BINS - 1].opened),
        (1, 0, 1)
    );
}

#[test]
fn timeline_partitions_match_the_exact_millisecond_set() {
    let mut events = Vec::new();
    let mut occupied = [false; 6000];
    for i in 0..230u64 {
        let offset = i * 25;
        let len = (i * 37) % 689;
        let end = (offset + len).min(6000);
        occupied[offset as usize..end as usize].fill(true);
        events.push(incident(900 - i, 1000 + offset, Some(1000 + end)));
    }
    let r = scan(snapshot(events).as_slice()).unwrap();
    for (i, bin) in r.bins.iter().enumerate() {
        let a = (r.summary.scope.boundary(i) - 1000) as usize;
        let b = (r.summary.scope.boundary(i + 1) - 1000) as usize;
        assert_eq!(
            bin.covered_ms as usize,
            occupied[a..b].iter().filter(|v| **v).count()
        );
    }
}
