use super::super::{Queries, channel};
use super::*;

fn reply(check: &mut Check, q: &mut Queries, at: Instant, report: Report) {
    let pending = q.0.try_recv().unwrap();
    pending.send((at, report)).unwrap();
    check.tick_at(Some(7), at);
    assert_eq!(check.current(), Some(report));
    assert!(q.0.try_recv().is_err());
}

#[test]
fn default_is_manual_and_enabling_does_not_bypass_a_cooldown() {
    let (mut c, mut q) = channel();
    let at = Instant::now();
    c.tick_at(Some(7), at);
    assert!(!c.watching() && q.0.try_recv().is_err());
    assert!(c.ask_at(7, at));
    reply(&mut c, &mut q, at, Report::Broadcast(State::Live));
    c.watch.minutes = 3;
    c.start_watch(7, at);
    c.tick_at(Some(7), at + Duration::from_secs(29));
    assert!(q.0.try_recv().is_err());
    let first = at + Duration::from_secs(30);
    c.tick_at(Some(7), first);
    reply(&mut c, &mut q, first, Report::Broadcast(State::Inactive));
    assert!(c.watch.notice.unwrap().contains("不再显示"));
    c.tick_at(Some(7), first + Duration::from_secs(179));
    assert!(q.0.try_recv().is_err());
    let second = first + Duration::from_secs(180);
    c.tick_at(Some(7), second);
    c.tick_at(Some(7), second + Duration::from_secs(80));
    reply(
        &mut c,
        &mut q,
        second + Duration::from_secs(80),
        Report::Broadcast(State::Live),
    );
    assert!(c.watch.notice.unwrap().contains("直播中状态"));
    assert_eq!(c.watch.changes.len(), 2);
}

#[test]
fn an_explicit_stop_or_reconnect_drops_the_response_and_never_rearms() {
    for stop in [true, false] {
        let (mut c, mut q) = channel();
        let now = Instant::now();
        c.tick_at(Some(7), now);
        c.start_watch(7, now);
        let old = q.0.try_recv().unwrap();
        if stop {
            c.stop_watch();
        } else {
            c.tick_at(None, now);
        }
        c.tick_at(Some(8), now + Duration::from_secs(500));
        assert!(!c.watching());
        assert!(old.send((now, Report::Broadcast(State::Live))).is_err());
        assert!(c.current().is_none() && c.watch.changes.is_empty());
        assert!(q.0.try_recv().is_err());
    }
}

#[test]
fn room_and_studio_stop_on_stale_sends_and_process_revocation_before_a_due_read() {
    use crate::production::chat::{Desk, Feed, Notice, Platform, Update};
    use serde_json::json;
    for room in [true, false] {
        for action in [
            "stale",
            "disabled",
            "new_link",
            "revoked",
            "gap",
            "stopping",
            "stale_snapshot",
        ] {
            let mut desk = Desk::from_platforms([(2, Platform::Twitch)], 0);
            let (tx, rx) = tokio::sync::mpsc::channel(4);
            let (feed, mut q) = Feed::new(rx);
            let src = desk.sources.get_mut(&2).unwrap();
            src.login = "private-channel".into();
            src.connect(feed);
            let mut s = json!({"source":"publishing","destinations":[{
                "destination":if room{"output-2"}else{"target-2"},
                "connection":7,"enabled":true,"progress_age_ms":1,"state":"sending"
            }]});
            if room {
                s["room_comments"] = json!({"version":1});
            }
            tx.try_send(Update::Twitch(Notice::Ready)).unwrap();
            desk.poll(&s, false, |_| panic!("unexpected output control"));
            let check = &mut desk
                .sources
                .get_mut(&2)
                .unwrap()
                .feed
                .as_mut()
                .unwrap()
                .check;
            assert_eq!(check.link, Some(7));
            let now = Instant::now() - Duration::from_secs(61);
            check.start_watch(7, now);
            q.0.try_recv()
                .unwrap()
                .send((now, Report::Broadcast(State::Live)))
                .unwrap();
            check.tick_at(Some(7), now);
            assert!(check.watching());
            match action {
                "stale" => s["destinations"][0]["progress_age_ms"] = 3001.into(),
                "disabled" => s["destinations"][0]["enabled"] = false.into(),
                "new_link" => s["destinations"][0]["connection"] = 8.into(),
                "revoked" => tx.try_send(Update::Stop("revoked")).unwrap(),
                "gap" => {
                    tx.try_send(Update::Twitch(Notice::Gap(1))).unwrap();
                    tx.try_send(Update::Twitch(Notice::Ready)).unwrap();
                }
                "stale_snapshot" => desk.suspend_checks(),
                "stopping" => {}
                _ => unreachable!(),
            }
            desk.poll(&s, action == "stopping", |_| {
                panic!("unexpected output control")
            });
            let src = &desk.sources[&2];
            assert!(q.0.try_recv().is_err(), "{action} made another request");
            if let Some(feed) = &src.feed {
                assert!(!feed.check.watching() && feed.check.current().is_none());
                assert!(feed.check.has_summary());
            } else {
                assert!(src.watch_stopped);
            }
        }
    }
}

#[test]
fn rate_limits_survive_pending_cancellation_and_manual_requests() {
    for change in [true, false] {
        let (mut c, mut q) = channel();
        let now = Instant::now();
        c.tick_at(Some(7), now);
        c.start_watch(7, now);
        q.0.try_recv()
            .unwrap()
            .send((now, Report::Limited(210)))
            .unwrap();
        if change {
            c.tick_at(None, now);
        } else {
            c.stop_watch();
        }
        c.tick_at(Some(7), now);
        assert!(!c.ask_at(7, now + Duration::from_secs(209)));
        c.start_watch(7, now);
        assert!(q.0.try_recv().is_err());
        c.tick_at(Some(7), now + Duration::from_secs(210));
        assert!(q.0.try_recv().is_ok());
    }
}

#[test]
fn unavailable_is_unknown_and_backoff_is_bounded_and_reset_by_success() {
    let (mut c, mut q) = channel();
    let mut now = Instant::now();
    c.tick_at(Some(7), now);
    c.start_watch(7, now);
    for delay in [120, 240, 480, 900, 900] {
        reply(&mut c, &mut q, now, Report::Unavailable);
        assert!(c.watch.notice.unwrap().contains("未知"));
        assert_eq!(c.watch.previous, None);
        now += Duration::from_secs(delay);
        c.tick_at(Some(7), now - Duration::from_millis(1));
        assert!(q.0.try_recv().is_err());
        c.tick_at(Some(7), now);
    }
    assert_eq!(c.watch.changes.len(), 1);
    reply(&mut c, &mut q, now, Report::Broadcast(State::Live));
    for i in 0..12 {
        now += Duration::from_secs(60);
        c.tick_at(Some(7), now);
        let next = if i % 2 == 0 {
            State::Upcoming
        } else {
            State::Live
        };
        reply(&mut c, &mut q, now, Report::Broadcast(next));
    }
    assert_eq!(c.watch.changes.len(), HISTORY);
}

#[test]
fn a_terminal_result_disarms_the_schedule_and_never_claims_viewer_playback() {
    for report in [
        Report::WrongChannel,
        Report::Authorization,
        Report::Broadcast(State::Ended),
    ] {
        let (mut c, mut q) = channel();
        let now = Instant::now();
        c.tick_at(Some(7), now);
        c.start_watch(7, now);
        reply(&mut c, &mut q, now, report);
        assert!(!c.watching() && c.watch.notice.is_some());
        c.tick_at(Some(7), now + Duration::from_secs(2000));
        assert!(q.0.try_recv().is_err());
    }
}
