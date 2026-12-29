use super::*;

#[test]
#[ignore = "packaged Windows room recorder and disposable profile"]
fn room_operator_hold_blocks_an_armed_ending_and_resumes_after_reattach() {
    let home = path("ORANGE_OUTPUT_TEST_HOME");
    assert_eq!(home, path("LOCALAPPDATA"));
    let dir = home.join("operator-room");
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
    let step = |id, hold: Value| json!({"id":id,"hold":hold,"transition":{"effect":"cut","duration_ms":0}});
    let preset = Preset::playback(
        &deck.scenes,
        &[
            step(1, json!({"kind":"operator"})),
            step(2, json!({"kind":"seconds","seconds":1})),
        ],
    );
    db.save_playlist(room.id, 0, Some(&preset)).unwrap();
    let m = manager();
    let (mut run, _, initial) = local_scene(
        &m,
        &dir,
        room.id,
        room.revision,
        Scene::new(3, "Intro".into()),
        false,
    );
    assert_eq!(initial.scene["playlist_operator"], true);
    let id = run.1.clone();
    let root = orange_sessions::user_data().unwrap();
    let mut op = Operator::open(&db, &m);
    for label in [
        "场景轮播",
        "核对轮播…",
        "本次轮播末项播完后自动下播",
        "确认轮播并自动下播",
    ] {
        op.press(Some(&run), label);
    }
    let first = op.wait(&run, |s| phase(s) == "ready" && s.scene["version"] == 1);
    let e = &first.scene["playlist"]["event"];
    let stale = json!({"command":"edit_playlist","session_id":id,"operation":"release","run":e["run"],"revision":e["revision"]});
    drop(op);
    thread::sleep(Duration::from_millis(2450));
    let rooms = orange_sessions::running(&root).unwrap();
    assert!(rooms.iter().any(|r| {
        r.id == room.id
            && r.scene_plan.as_ref().is_some_and(|s| {
                s.contains("等待手动切场") && s.contains("自动下播") && !s.contains("private")
            })
    }));
    let mut op = Operator::open(&db, &m);
    assert_eq!(run.snapshot().scene["version"], 1);
    op.press(Some(&run), "确认切入下一项");
    let again = op.wait(&run, |s| phase(s) == "ready" && s.scene["version"] == 3);
    assert_eq!(again.scene["playlist"]["event"]["round"], 2);
    assert!(request(m.address, &m.token, stale).is_err());
    op.press(Some(&run), "确认切入下一项");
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
    let releases = events.iter().filter(|e| e["phase"] == "released").count();
    assert_eq!(releases, 2);
    let last = events.iter().find(|e| e["phase"] == "final_hold").unwrap();
    let stopped = events.last().unwrap();
    assert_eq!(stopped["phase"], "stopping");
    assert_eq!(
        stopped["sample_48k"],
        last["sample_48k"].as_u64().unwrap() + 48000
    );
    assert_eq!(db.playlist().unwrap().1.unwrap(), preset);
    eprintln!(
        "Operator room evidence {}",
        json!({"releases":releases,"overview":true,"stale_denied":true,"background_wait_ms":2450,"end_reason":"playlist_stop","final_samples":48000,"sealed":true})
    );
}
