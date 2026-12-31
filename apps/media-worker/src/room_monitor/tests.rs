use super::*;

#[test]
fn room_monitor_includes_only_unresolved_incidents_without_private_contents() {
    let recording = silence::Lane {
        phase: silence::Phase::Acknowledged,
        seconds: 3,
        incidents: 7,
        elapsed_ms: 3400,
    };
    let sound = silence::Status {
        revision: 5,
        stream: Default::default(),
        recording,
    };
    let mut picture = watch::Lane {
        output: watch::Output::Portrait,
        mode: watch::Mode::Still,
        seconds: 5,
        phase: watch::Phase::Alert,
        black: false,
        incidents: 2,
        elapsed_ms: 5200,
    };
    let active = incidents(
        sound,
        watch::Status {
            revision: 12,
            lanes: vec![picture],
        },
    );
    assert_eq!(active.len(), 2);
    assert_eq!(active[0].revision, 5);
    assert!(active[0].acknowledged);
    assert_eq!(active[1].revision, 12);
    assert_eq!(
        active[1].signal,
        Signal::Picture {
            output: watch::Output::Portrait,
            black: false
        }
    );
    let raw = serde_json::to_string(&active).unwrap();
    for private in [
        "pixels",
        "peak",
        "pcm",
        "jpeg",
        "camera",
        "path",
        "threshold",
        "token",
    ] {
        assert!(!raw.contains(private));
    }
    picture.phase = watch::Phase::Covered;
    assert!(
        incidents(
            Default::default(),
            watch::Status {
                revision: 14,
                lanes: vec![picture]
            }
        )
        .is_empty()
    );
}
