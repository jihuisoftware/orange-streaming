//! Keep constant space per part. A missing or mismatched picture makes
//! the whole mapping unavailable rather than shifting later cues.
use orange_sessions::RecordingClock;

#[derive(Default)]
pub(super) enum Clock {
    #[default]
    Empty,
    Continuous {
        first: u64,
        last: u64,
        step: u64,
    },
    Unavailable,
}

impl Clock {
    pub(super) fn written(&mut self, stamp: Option<(u64, usize)>, ts: u32, video: &[u8]) {
        let Some((at, count @ (1600 | 1920))) = stamp else {
            *self = Self::Unavailable;
            return;
        };
        let step = count as u64;
        // Both FLV and fMP4 begin at the first written keyframe. Native
        // AVC has no composition offset. The wire timestamp wraps at 2^32 ms.
        if (at / 48) as u32 != ts
            || !at.is_multiple_of(step)
            || video.get(2..5) != Some(&[0, 0, 0][..])
        {
            *self = Self::Unavailable;
            return;
        }
        match self {
            Self::Empty if video.starts_with(&[0x17, 1]) => {
                *self = Self::Continuous {
                    first: at,
                    last: at,
                    step,
                };
            }
            Self::Continuous {
                last,
                step: previous,
                ..
            } if step == *previous && last.checked_add(step) == Some(at) => *last = at,
            _ => *self = Self::Unavailable,
        }
    }

    pub(super) fn sealed(&self, run: u64, part: u32, complete: bool) -> Option<RecordingClock> {
        let Self::Continuous { first, last, step } = *self else {
            return None;
        };
        complete.then_some(RecordingClock {
            run,
            part,
            first_48k: first,
            last_48k: last,
            step_48k: step,
        })
    }
}

#[test]
fn programme_origin_survives_wire_wrap_and_never_bridges_a_missing_picture() {
    let first = u64::from(u32::MAX) / 40 * 1920;
    let key = [0x17, 1, 0, 0, 0, 1];
    let next = [0x27, 1, 0, 0, 0, 1];
    let stamp = |at| Some((at, 1920));
    let wire = |at: u64| (at / 48) as u32;
    let mut clock = Clock::default();
    clock.written(stamp(first), wire(first), &key);
    clock.written(stamp(first + 1920), wire(first + 1920), &next);
    assert_eq!(clock.sealed(3, 4, true).unwrap().last_48k, first + 1920);
    assert!(clock.sealed(3, 4, false).is_none());
    for (frame, ts, picture) in [
        (stamp(3840), 80, next),
        (None, 40, next),
        (stamp(1920), 41, next),
        (stamp(1920), 40, [0x27, 1, 0, 0, 1, 1]),
        (Some((1600, 1600)), 33, next),
        (stamp(0), 0, next),
    ] {
        let mut clock = Clock::default();
        clock.written(stamp(0), 0, &key);
        clock.written(frame, ts, &picture);
        clock.written(stamp(3840), 80, &key);
        assert!(clock.sealed(1, 1, true).is_none());
    }
}
