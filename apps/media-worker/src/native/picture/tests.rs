use super::*;

fn picture(pixels: &[u8], epoch: Tap) -> Picture<'_> {
    Picture {
        pixels,
        size: (48, 27),
        epoch,
    }
}

fn state(mode: Mode) -> State {
    let mut state = State {
        lanes: vec![Track::new(Output::Recording)],
        ..Default::default()
    };
    let set = Edit::Set {
        output: Output::Recording,
        expected: 0,
        mode,
        seconds: 3,
    };
    state.edit(set).unwrap();
    assert!(state.edit(set).is_err());
    assert!(
        state
            .edit(Edit::Set {
                output: Output::Portrait,
                expected: 1,
                mode,
                seconds: 10
            })
            .is_err()
    );
    assert!(
        state
            .edit(Edit::Set {
                output: Output::Recording,
                expected: 1,
                mode,
                seconds: 1
            })
            .is_err()
    );
    state
}

#[test]
fn one_changed_cell_rearms_an_acknowledged_incident_and_black_is_separate() {
    for step in [1600, 1920] {
        let mut state = state(Mode::Still);
        let mut image = vec![192; 48 * 27 * 4];
        let mut feed = |state: &mut State| {
            let sample = state.through;
            state.through += step;
            image[3] ^= 1;
            state.lanes[0].inspect(sample, state.through, picture(&image, Tap::Stream))
        };
        for _ in 1..144000 / step {
            assert!(feed(&mut state).is_none());
        }
        let first = feed(&mut state).unwrap();
        assert_eq!(first.kind, Kind::Opened);
        assert!(!first.black);
        assert_eq!(first.at_48k, 144000);
        let ack = Edit::Acknowledge {
            expected: 1,
            incident: 1,
            output: Output::Recording,
        };
        let event = state.edit(ack).unwrap().1.unwrap();
        assert_eq!(event.kind, Kind::Acknowledged);
        assert!(state.edit(ack).is_err());
        assert!(feed(&mut state).is_none());
        let track = &mut state.lanes[0];
        let start = state.through;
        image[20] = 98;
        let change = track
            .inspect(start, start + step, picture(&image, Tap::Stream))
            .unwrap();
        assert_eq!(change.kind, Kind::Recovered);
        assert!(change.valid());
        image.fill(0);
        let since = start + step;
        for i in 0..144000 / step {
            let at = since + i * step;
            image[0] = i as u8 % 13;
            let event = track.inspect(at, at + step, picture(&image, Tap::Stream));
            if at + step == since + 144000 {
                let event = event.unwrap();
                assert!(event.valid() && event.black && event.incident == 2);
            } else {
                assert!(event.is_none());
            }
        }
        assert!(
            state
                .edit(Edit::Acknowledge {
                    expected: 2,
                    incident: 1,
                    output: Output::Recording
                })
                .is_err()
        );
        let event = state.lanes[0]
            .suspend(Phase::Covered, since + 144000)
            .unwrap();
        assert_eq!(event.kind, Kind::Interrupted);
        assert_eq!(state.lanes[0].lane.elapsed_ms, 0);
        assert!(state.lanes[0].previous.is_empty());
    }
}

#[test]
fn black_only_rejects_a_poster_and_cannot_bridge_a_recording_pause() {
    let mut state = state(Mode::Black);
    let track = &mut state.lanes[0];
    let mut image = vec![0; 48 * 27 * 4];
    image[0] = 13;
    let frame = |i: u64, pixels: &[u8], track: &mut Track| {
        let epoch = u64::from(i >= 160);
        track.inspect(
            i * 1920,
            (i + 1) * 1920,
            picture(pixels, Tap::Recording { run: 1, epoch }),
        )
    };
    for i in 0..90 {
        assert!(frame(i, &image, track).is_none());
    }
    assert_eq!(track.lane.phase, Phase::Clear);
    image[0] = 0;
    for i in 90..234 {
        assert!(frame(i, &image, track).is_none());
    }
    let event = frame(234, &image, track).unwrap();
    assert!(event.valid() && event.black && event.incident == 1);
    assert_eq!(event.since_48k, 160 * 1920);
    state.through = 235 * 1920;
    let close = state
        .edit(Edit::Set {
            expected: 1,
            output: Output::Recording,
            mode: Mode::Off,
            seconds: 3,
        })
        .unwrap()
        .1
        .unwrap();
    assert_eq!(close.kind, Kind::Reset);
    assert!(close.valid());
}
