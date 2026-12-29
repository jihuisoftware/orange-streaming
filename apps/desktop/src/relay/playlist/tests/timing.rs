use super::*;
#[test]
#[ignore = "packaged room worker and disposable room store"]
fn timed_room_list_can_cancel_start_early_and_finish_on_its_own() {
    let home = path("ORANGE_OUTPUT_TEST_HOME");
    assert_eq!(home, path("LOCALAPPDATA"));
    let dir = home.join("timed-room");
    std::fs::create_dir(&dir).unwrap();
    let mut db = RoomStore::open().unwrap();
    let created = db.create("Local room").unwrap();
    let mut room = db.select(created.id).unwrap();
    let mut deck = Deck::default();
    for (i, s) in deck.scenes.iter_mut().enumerate() {
        s.name = format!("private-playlist-{i}");
        s.layers.clear();
        s.tone = false;
        s.background = if i == 0 { [68, 8, 8] } else { [8, 8, 68] };
    }
    db.save_scenes(&mut room, &deck).unwrap();
    let step = |id| json!({"id":id,"hold":{"kind":"seconds","seconds":1},"transition":{"effect":"cut","duration_ms":0}});
    let preset = Preset::playback(&deck.scenes, &[step(1), step(2)]);
    db.save_playlist(room.id, 0, Some(&preset)).unwrap();
    let m = manager();
    let intro = Scene::new(3, "Intro".into());
    let (mut run, _, initial) = local_scene(&m, &dir, room.id, room.revision, intro, false);
    let id = run.1.clone();
    assert_eq!(initial.scene["playlist_clock"], true);
    let root = orange_sessions::user_data().unwrap();
    let launch = |op: &mut Operator| {
        for label in [
            "场景轮播",
            "定时开始轮播",
            "填入 5 秒后",
            "核对轮播…",
            "本次轮播末项播完后自动下播",
            "确认定时轮播并自动下播",
        ] {
            op.press(Some(&run), label);
        }
        op.wait(&run, |s| {
            phase(s) == "ready" && s.scene["playlist"]["event"]["start"].is_object()
        })
    };
    let mut op = Operator::open(&db, &m);
    let first = launch(&mut op);
    let first_event = &first.scene["playlist"]["event"];
    assert!(first_event["finish_after"].is_object());
    op.press(Some(&run), "停止轮播");
    op.wait(&run, |s| phase(s) == "cancelled");
    assert_eq!(run.snapshot().scene["version"], 0);
    drop(op);
    let mut op = Operator::open(&db, &m);
    let next = launch(&mut op);
    let last = next.scene["playlist"]["event"]["run"].clone();
    let stale = json!({"command":"edit_playlist","session_id":id,"operation":"next","run":first_event["run"],"revision":first_event["revision"]});
    assert!(request(m.address, &m.token, stale).is_err());
    let rooms = orange_sessions::running(&root).unwrap();
    assert!(rooms.iter().any(|r| {
        r.id == room.id
            && r.scene_plan
                .as_ref()
                .is_some_and(|s| s.contains("指定时刻") && s.contains("自动下播"))
    }));
    op.press(Some(&run), "立即开始轮播");
    op.wait(&run, |s| s.scene["version"] == 1);
    drop(op);
    let until = Instant::now() + Duration::from_secs(16);
    loop {
        if let Some(reason) = orange_sessions::end_reason(&root, &id).unwrap() {
            assert_eq!(reason, "playlist_stop");
            break;
        }
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(80));
    }
    run.1.clear();
    let record = orange_sessions::record(&root, room.id, &id).unwrap();
    assert!(record.lost == 0 && record.recordings.len() == 1 && record.recordings[0].complete);
    let events = record
        .events
        .iter()
        .rev() // The room history is newest first.
        .filter(|e| e.2 == "playlist")
        .map(|e| serde_json::from_str::<Value>(&e.3).unwrap())
        .collect::<Vec<_>>();
    let trace = events
        .iter()
        .filter(|e| e["run"] == last)
        .collect::<Vec<_>>();
    assert_eq!(trace.last().unwrap()["phase"], "stopping");
    let shots = trace
        .iter()
        .filter(|e| e["phase"] == "triggered")
        .collect::<Vec<_>>();
    assert_eq!(shots.len(), 4);
    let launch = &shots[0]["start"];
    let approved = launch["at"]["unix_seconds"].as_u64().unwrap() * 1000;
    let fired = launch["fired_unix_ms"].as_u64().unwrap();
    assert!(launch["early"] == true && fired < approved);
    assert_eq!(
        trace.last().unwrap()["sample_48k"],
        shots[0]["sample_48k"].as_u64().unwrap() + 4 * 48000
    );
    assert_eq!(db.playlist().unwrap().1.unwrap(), preset);
    eprintln!(
        "Timed room evidence {}",
        json!({"cancelled_before_first":true,"stale_denied":true,
        "overview":true,"unchanged_preset":true,"manual_lead_ms":approved-fired,
        "steps":shots.len(),"end_reason":"playlist_stop","sealed":true})
    );
}
