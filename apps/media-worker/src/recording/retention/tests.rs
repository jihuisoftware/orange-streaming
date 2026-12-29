use super::*;

fn open(s: &mut State, n: u32) {
    s.open(n, PathBuf::from(format!("private-{n}")));
    s.update(n, 1200);
}
fn protect(s: &mut State, part: u32) -> bool {
    s.keep(
        Keep {
            run: 1,
            part,
            limit: 1,
        },
        None,
    )
    .is_ok()
}
#[test]
fn both_sides_of_an_expiry_race_have_one_winner() {
    for keep_first in [true, false] {
        let mut s = State::default();
        open(&mut s, 1);
        assert_eq!(s.seal(1, true, 1), (vec![1], None));
        open(&mut s, 2);
        if keep_first {
            assert!(protect(&mut s, 1));
        }
        let (handles, victim) = s.seal(2, true, 1);
        assert_eq!(handles, [2]);
        assert_eq!(victim, (!keep_first).then_some(1));
        assert!(!protect(&mut s, 1));
        let v = s.status(true);
        assert_eq!(v.count, u32::from(keep_first));
        assert_eq!(v.count, v.unconfirmed);
        assert_eq!(v.candidates.len(), 1);
        assert!(v.candidates[0].closed);
        assert!(!serde_json::to_string(&v).unwrap().contains("private"));
    }
}

#[test]
fn protecting_a_draining_part_does_not_consume_the_rolling_allowance() {
    let mut s = State::default();
    open(&mut s, 1);
    open(&mut s, 2);
    assert!(protect(&mut s, 1));
    assert_eq!(s.seal(1, true, 1), (vec![], None));
    for n in 2..=500 {
        open(&mut s, n + 1);
        let (held, victim) = s.seal(n, true, 1);
        assert_eq!(held, [n]);
        assert_eq!(victim, (n > 2).then_some(n - 1));
        assert_eq!(s.available.len(), 2);
    }
    assert_eq!(s.seal(501, false, 1), (vec![500], None));
    assert!(s.status(false).candidates.is_empty());
    assert_eq!(s.status(true).last, Some(1));
}
