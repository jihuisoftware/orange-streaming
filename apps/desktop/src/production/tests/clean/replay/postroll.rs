//! Verify a delayed replay while recording-only audio and clean pictures
//! stay separate from the two RTMP receivers.
use super::*;

#[test]
#[ignore = "packaged worker, private recording, two loopback receivers and FFmpeg"]
fn postroll_save_spans_segments_and_keeps_clean_sound_private() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let (dir, _, mut panel) = prepare(&format!("postroll-{}", rate.fps()));
        let mut editor = input(&dir);
        let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
        let addrs = ports
            .each_ref()
            .map(|p| p.local_addr().unwrap().to_string());
        drop(ports);
        let mut wide = listen(&dir, &addrs[0], "wide");
        let mut tall = listen(&dir, &addrs[1], "tall");
        panel.profile.rate = rate;
        panel.destinations = vec![
            destination(&addrs[0], Canvas::Landscape),
            destination(&addrs[1], Canvas::Portrait),
        ];
        panel.recording.as_mut().unwrap().clean = true;
        panel.recording.as_mut().unwrap().segment_seconds = 2;
        panel.open = true;
        begin(&mut panel, &editor);
        let ctx = egui::Context::default();
        let click = |p: &mut Panel, e: &mut Editor, label: &str| {
            preload::click_in(&ctx, p, e, label, &["studio-check"]);
        };
        let status = |p: &Panel, check: fn(&Value) -> bool| wait(p.active.as_ref().unwrap(), check);
        let initial = status(&panel, |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 800
                && s["destinations"]
                    .as_array()
                    .is_some_and(|ds| ds.len() == 2 && ds.iter().all(|d| d["state"] == "sending"))
        });
        let session = initial["session_id"].as_str().unwrap();
        assert_eq!(initial["recording"]["clean"], true);
        click(&mut panel, &mut editor, "开启缓存");
        status(&panel, |s| {
            s["recording"]["replay"]["available_ms"]
                .as_u64()
                .unwrap_or(0)
                >= 3400
        });
        click(&mut panel, &mut editor, "再录 5 秒");
        let collecting = status(&panel, |s| {
            s["recording"]["replay"]["collecting"]["after_ms"] == 5000
        });
        assert_eq!(collecting["recording"]["replay"]["count"], 0);
        click(&mut panel, &mut editor, "取消延后保存");
        let cancelled = status(&panel, |s| {
            s["recording"]["replay"]["notice"].is_string()
                && s["recording"]["replay"]["saving"] == false
        });
        assert_eq!(cancelled["recording"]["replay"]["count"], 0);
        assert_eq!(cancelled["recording"]["replay"]["ready"], true);
        click(&mut panel, &mut editor, "再录 2 秒");
        let active = status(&panel, |s| {
            s["recording"]["replay"]["collecting"]["after_ms"] == 2000
        });
        let replay = &active["recording"]["replay"];
        let before = replay["collecting"]["before_ms"].as_u64().unwrap();
        assert!(before >= 3400);
        assert_eq!(replay["ready"], false);
        let cancel = json!({"command":"instant_replay","edit":{"run":active["recording"]["run"],"revision":replay["revision"],"seen_ms":replay["seen_ms"],"operation":{"op":"cancel_after"}}});
        let done = status(&panel, |s| {
            let cache = &s["recording"]["replay"];
            assert!(cache["last"]["error"].is_null(), "{cache}");
            cache["last"]["clip"]["number"] == 1 && cache["saving"] == false
        });
        assert!(
            panel
                .active
                .as_ref()
                .unwrap()
                .fixture_command(cancel)
                .is_err()
        );
        assert_eq!(done["recording"]["replay"]["last"]["registered"], true);
        assert_eq!(done["recording"]["replay"]["count"], 1);
        assert_eq!(done["recording"]["state"], "recording");
        assert!(done["recording"]["parts"].as_u64().unwrap() > 1);
        for i in 0..2 {
            assert_eq!(
                done["destinations"][i]["connection"],
                initial["destinations"][i]["connection"]
            );
            assert_eq!(done["destinations"][i]["quality"]["skipped_frames"], 0);
            assert_eq!(done["destinations"][i]["quality"]["retries"], 0);
        }
        stop(&mut panel);
        finish(&mut wide);
        finish(&mut tall);
        let history = orange_sessions::record(&background::root(), 1, session).unwrap();
        assert!(history.recordings.len() >= 2 && history.recordings.iter().all(|p| p.complete));
        assert_eq!(history.saved_clips.len(), 1);
        let clip = &history.saved_clips[0];
        let file = Path::new(&clip.path);
        let measured = inspect(file, true);
        assert_eq!(measured["frames"], clip.frames);
        let tail = orange_program::recording::recovery::inspect(file)
            .unwrap()
            .timing
            .tail_us()
            .unwrap();
        assert!((-3000..=25000).contains(&tail));
        let duration = clip.duration_ms;
        assert!(
            (before + 2000..=before + 2100).contains(&duration),
            "{before} {duration}"
        );
        let public = ["wide.flv", "tall.flv"].map(|name| inspect(&dir.join(name), false));
        println!(
            "Postroll evidence {}",
            json!({"fps":rate.fps(),"before_ms":before,"after_ms":2000,
            "duration_ms":duration,"tail_us":tail,"parts":history.recordings.len(),"private":measured,"public":public,
            "skips":0,"retries":0,"cancelled_first":true,"stale_cancel_rejected":true})
        );
    }
}
