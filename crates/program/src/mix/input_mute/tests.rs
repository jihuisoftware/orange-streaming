use super::*;
mod timer;
const LIVE: Option<Permit> = Some(Permit { mix: 7, gate: 2 });
fn release(input: Input) -> Edit {
    Edit::Release {
        input,
        revision: 1,
        mix: 7,
        gate: 2,
        through_48k: 1920,
    }
}
#[test]
fn input_mute_discards_delayed_and_pre_release_samples_on_all_outputs() {
    use crate::mix::{InputBlock, Router};
    const N: usize = 480;
    let mut routes = Router::default();
    let mut raw = Levels::default();
    raw.effects.mic_ms = 10;
    raw.effects.system_ms = 10;
    let mut block = |locks: Locks, mic: i16, desktop: i16, queued: usize, expected: i16| {
        let read = |sample| InputBlock {
            pcm: [sample; N],
            reset: false,
            queued,
            consumed: N,
            ..Default::default()
        };
        let out = routes.mix(
            locks.apply(raw),
            &[[111; N]; 3],
            Some(&[22; N]),
            &read(mic),
            &read(desktop),
        );
        for track in [out.stream, out.recording, out.monitor] {
            assert_eq!(track.pcm, [expected; N]);
        }
    };
    let none = Locks::default();
    let both = Locks {
        microphone: true,
        system: true,
    };
    let system = Locks {
        microphone: false,
        system: true,
    };
    block(none, 600, 1200, N, 133);
    block(none, 900, 1300, N, 1933);
    block(both, 9000, 10000, N, 133);
    block(both, 9000, 10000, N, 133);
    block(system, 9000, 10000, 2 * N, 133);
    block(system, 9000, 10000, N, 133);
    block(system, 320, 10000, N, 133);
    block(none, 320, 10000, N, 453);
    block(none, 320, 800, N, 453);
    block(none, 320, 800, N, 1253);
}
fn locked() -> Controller {
    let mut c = Controller::default();
    for input in [Input::Microphone, Input::System] {
        c.request(Edit::Mute { input }, None).unwrap();
    }
    assert!(c.status().pending);
    assert!(c.begin(0, None).holds(Input::Both));
    assert!(c.status().last.is_none() && c.status().pending);
    let event = c.finish(1920).unwrap();
    assert!(event.valid() && c.status().valid());
    assert_eq!(event.input, Input::Both);
    c
}
#[test]
fn input_mute_release_is_for_one_current_source_and_expires() {
    let mut c = locked();
    let r = release(Input::System);
    assert!(c.request(release(Input::Both), LIVE).is_err());
    for permit in [
        None,
        Some(Permit { mix: 6, gate: 2 }),
        Some(Permit { mix: 7, gate: 3 }),
    ] {
        assert!(c.request(r, permit).is_err());
    }
    c.request(r, LIVE).unwrap();
    c.request(r, LIVE).unwrap();
    assert!(c.request(release(Input::Microphone), LIVE).is_err());
    let applied = c.begin(1920, LIVE);
    assert!(applied.microphone && !applied.system);
    assert!(c.status().locks().holds(Input::Both));
    assert_eq!(c.finish(3840).unwrap().outcome, Outcome::Released);
    assert!(c.request(r, LIVE).is_err());
    let mut late = locked();
    late.begin(145920, LIVE);
    late.finish(147840);
    assert!(late.request(r, LIVE).is_err());
    let mut wire = serde_json::to_value(r).unwrap();
    wire["device"] = "no".into();
    assert!(serde_json::from_value::<Edit>(wire).is_err());
}
#[test]
fn input_mute_preempts_release_and_never_grants_a_route() {
    let mut c = locked();
    c.request(release(Input::Microphone), LIVE).unwrap();
    c.request(
        Edit::Mute {
            input: Input::System,
        },
        None,
    )
    .unwrap();
    let applied = c.begin(1920, LIVE);
    assert!(applied.holds(Input::Both));
    let mut raw = Levels::default();
    raw.routes.monitor.microphone = false;
    raw.system.muted = true;
    assert_eq!(Locks::default().apply(raw), raw);
    let levels = applied.apply(raw);
    assert!(
        !levels.routes.recording.system
            && !levels.routes.stream.microphone
            && !levels.routes.monitor.system
    );
    assert_eq!(levels.presenter, raw.presenter);
    assert_eq!(levels.programme, raw.programme);
    assert_eq!(c.finish(3840).unwrap().outcome, Outcome::Muted);
    for permit in [
        None,
        Some(Permit { mix: 8, gate: 2 }),
        Some(Permit { mix: 7, gate: 4 }),
    ] {
        let mut c = locked();
        c.request(release(Input::Microphone), LIVE).unwrap();
        assert!(c.begin(1920, permit).holds(Input::Both));
        let event = c.finish(3840).unwrap();
        assert!(event.valid());
        assert_eq!(event.outcome, Outcome::Cancelled);
    }
}
