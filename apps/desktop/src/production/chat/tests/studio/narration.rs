//! The narration uses a visible presenter's voice and the same mix as
//! ordinary inserts. No microphone, chat, model or external target.
use super::*;
use orange_program::scene::{card::Spec, playlist::Hold, transition::Transition};

#[test]
#[ignore = "packaged workers and an installed local Mandarin voice"]
fn card_voice_follows_the_presenter_and_stops_on_takeover() {
    let (dir, editor, mut panel, asset) = setup_offline("host-reading");
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let initial = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1200
    });
    assert_eq!(initial["card"]["narrator"], "host");
    let session = initial["session_id"].as_str().unwrap().to_owned();
    let mut scene = Scene::new(3, "presenter".into());
    scene.add(Input::Pattern).unwrap();
    scene
        .add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
    let item = json!({"scene":scene,"captures":{},"hold":Hold::Seconds{seconds:2},
        "transition":Transition::default(),"cue":{"card":1,"delay_seconds":1}});
    let spec = Spec {
        title: "不读标题".into(),
        text: "欢迎来到宠物街，今天先去花店门口，看看正在晒太阳的小橘猫。".into(),
        seconds: 3,
        ..Default::default()
    };
    let mut start = json!({"command":"start_playlist","playlist":{
        "items":[item,item],"cards":[spec],"card_epoch":initial["scene"]["card_sync"]["epoch"],
        "rounds":1,"gate":initial["standby"]["revision"],"expected":initial["scene"]["version"],
        "prior":0,"automatic":0,"narration":{"items":[1,2],"host_revision":9999999}
    }});
    assert!(run.fixture_command(start.clone()).is_err());
    start["playlist"]["narration"]["host_revision"] = initial["handoff"]["revision"].clone();
    let run_id = run.fixture_command(start).unwrap()["playlist_run"]
        .as_u64()
        .unwrap();
    let speaking = wait(run, |s| {
        s["scene"]["playlist"]["card"]["reading"]["started"] == true
            && s["scene"]["playlist"]["ready"] == true
    });
    let first = speaking["scene"]["sample_48k"].as_u64().unwrap();
    assert_eq!(speaking["scene"]["version"], 1);
    assert!(speaking["scene"]["renderer_pid"].is_number());
    assert!(
        speaking["scene"]["playlist"]["card"]["remaining_ms"]
            .as_u64()
            .unwrap()
            > 3000
    );
    let edit = |s: &Value, op: &str| {
        json!({"command":"edit_playlist","run":run_id,
        "revision":s["scene"]["playlist"]["event"]["revision"],"operation":op})
    };
    thread::sleep(Duration::from_millis(750));
    run.fixture_command(edit(&speaking, "pause")).unwrap();
    let frozen = wait(run, |s| s["scene"]["playlist"]["paused"] == true);
    let paused = frozen["scene"]["playlist"]["card"]["reading"]["remaining_ms"].clone();
    let pause_at = frozen["recording"]["duration_ms"].as_u64().unwrap();
    let later = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() > pause_at + 1500
    });
    assert_eq!(
        later["scene"]["playlist"]["card"]["reading"]["remaining_ms"],
        paused
    );
    assert_eq!(later["scene"]["version"], 1);
    run.fixture_command(edit(&later, "resume")).unwrap();
    let final_shot = wait(run, |s| {
        s["scene"]["version"] == 2 && s["scene"]["playlist"]["card"]["reading"]["started"] == true
    });
    let second = final_shot["scene"]["sample_48k"].as_u64().unwrap();
    assert!(second > first + 5 * 48000);
    assert_eq!(final_shot["scene"]["playlist"]["active"], false);
    assert!(
        run.fixture_command(json!({"command":"mute_narration","run":run_id+1}))
            .is_err()
    );
    thread::sleep(Duration::from_millis(750));
    run.fixture_command(
        json!({"command":"set_handoff","expected":final_shot["handoff"]["revision"],"human":true}),
    )
    .unwrap();
    let human = wait(run, |s| {
        s["handoff"]["human"] == true && s["handoff"]["pending"] == false
    });
    assert!(human["scene"]["playlist"]["card"]["reading"].is_null());
    assert_eq!(human["scene"]["playlist"]["card"]["visible"], true);
    run.fixture_command(
        json!({"command":"set_handoff","expected":human["handoff"]["revision"],"human":false}),
    )
    .unwrap();
    let restored = wait(run, |s| {
        s["handoff"]["human"] == false && s["handoff"]["pending"] == false
    });
    assert!(restored["scene"]["playlist"]["card"]["reading"].is_null());
    assert_eq!(restored["dialogue_memory"]["turns"], 0);
    thread::sleep(Duration::from_millis(1300));
    stop(&mut panel);
    let video = movies(&dir);
    assert_eq!(video.len(), 1);
    let audio = decoded(&video[0], "audio");
    let samples = audio.as_chunks::<2>().0;
    let peak = |slice: &[[u8; 2]]| {
        slice
            .iter()
            .map(|n| i16::from_le_bytes(*n).unsigned_abs())
            .max()
            .unwrap()
    };
    let tail = peak(&samples[samples.len() - 24000..]);
    let p = pause_at as usize * 48;
    let gap = peak(&samples[p + 19200..p + 48000]);
    let first_peak = peak(&samples[..p]);
    let after_resume = peak(&samples[p + 90000..second as usize]);
    let final_peak = peak(&samples[second as usize + 48000..]);
    assert!(tail <= 2 && gap <= 2, "pause {gap} tail {tail}");
    assert!(
        first_peak > 650 && after_resume > 650 && final_peak > 650,
        "{first_peak} {after_resume} {final_peak}"
    );
    let home = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let log = orange_sessions::record(&home, 1, &session).unwrap();
    assert_eq!(log.lost, 0);
    let notes = log
        .events
        .iter()
        .filter(|e| e.2 == "scene_card")
        .map(|e| e.3.clone())
        .collect::<Vec<_>>();
    for (action, count) in [("开始朗读", 2), ("朗读完毕", 1), ("取消朗读", 1)] {
        assert_eq!(notes.iter().filter(|s| s.contains(action)).count(), count);
    }
    let report = json!({"os":std::env::consts::OS,"version":env!("CARGO_PKG_VERSION"),"configured_hold_seconds":2,"configured_card_seconds":3,
        "takes_48k":[first,second],"events":notes,"pause_ms":pause_at,"recording_continued":true,
        "peak_before_pause":first_peak,"peak_while_paused":gap,"peak_after_resume":after_resume,"peak_last_shot":final_peak,
        "peak_after_return":tail,"stale_approval_refused":true,"stale_mute_refused":true,"memory_turns":0});
    fs::write(
        dir.join("verified.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    println!("Presenter narration {report}");
}
