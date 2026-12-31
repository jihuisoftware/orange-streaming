//! Exercise the real desktop request, model, local TTS, renderer and MP4.
//! No hardware inputs, viewer messages or external destinations.
use super::*;

#[test]
#[ignore = "packaged workers, local Ollama model, Mandarin speech and FFmpeg"]
fn operator_questions_measure_only_delivered_text_answers() {
    let model = std::env::var("ORANGE_TEST_NATIVE_MODEL").unwrap();
    let count = if std::env::var("ORANGE_TEST_TEXT_SERIES").as_deref() == Ok("1") {
        30
    } else {
        2
    };
    for actor in ["orange-duck", "studio-fox", "seed-san"] {
        exercise_questions(actor, &model, count, None);
    }
}

#[test]
#[ignore = "matching packaged workers, local language model and Mandarin voice"]
fn compare_operator_history_windows() {
    let model = std::env::var("ORANGE_TEST_NATIVE_MODEL").unwrap();
    for limit in [6, 2] {
        exercise_questions("orange-duck", &model, 30, Some(limit));
    }
}

fn exercise_questions(actor: &str, model: &str, count: usize, comparison: Option<u8>) {
    let name = comparison.map_or_else(|| format!("text-{actor}"), |n| format!("context-{n}"));
    let (dir, _, mut panel) = prepare(&name);
    let asset = orange_avatar::Asset::Builtin { id: actor.into() };
    let mut editor = Editor::with_assets(Deck::default(), Ok(ImageStore::new(&dir))).independent();
    editor.select_actor(&asset, "主持");
    let sheet = json!({"version":1,"name":"小橘","opening":"","sheet":{"review_answers":false,
        "show_captions":true,"insert_wait_secs":180}});
    fs::write(dir.join("presenter.json"), sheet.to_string()).unwrap();
    panel.host_profile(&dir);
    panel.host.enabled = true;
    if let Ok(n) = std::env::var("ORANGE_TEST_DESK_THREADS") {
        panel.speaker.set_test_threads(n.parse().unwrap());
    }
    let warm = panel.speaker.warm_test(model);
    begin(&mut panel, &editor);
    let initial = wait(current(&panel), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 600
    });
    let mut scene = Scene::new(3, "文字提问".into());
    scene.add(Input::Pattern).unwrap();
    scene
        .add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
    current(&panel).send(json!({"command":"take_scene","scene":scene,"expected":initial["scene"]["version"],"captures":{}}));
    let s = wait(current(&panel), |s| {
        s["scene"]["host_present"] == true
            && s["scene"]["renderer_pid"].is_number()
            && s["scene"]["pending"] == false
    });
    assert_eq!(s["text_timing"]["version"], 1);
    assert!(s["text_timing"]["last"].is_null());
    let run = current(&panel);
    assert_eq!(s["dialogue_memory"]["context_limit"], 6);
    let revision = s["handoff"]["revision"].clone();
    let limit = comparison.unwrap_or(6);
    let change = |expected: &Value, n: u8| json!({"command":"set_dialogue_context","host_revision":revision,"expected":expected,"limit":n});
    let previous = s["dialogue_memory"]["revision"].clone();
    let stale = s["text_timing"].clone();
    if comparison.is_some() {
        run.fixture_command(change(&previous, limit)).unwrap();
    }
    let s = run.fixture_command(json!({"command":"snapshot"})).unwrap();
    assert_eq!(s["dialogue_memory"]["context_limit"], limit);
    if limit != 6 {
        assert!(run.fixture_command(change(&previous, 6)).is_err());
        let mut late = crate::production::host::response_time::typed(model, "过期", false, &stale);
        late["host_revision"] = revision.clone();
        late["request_id"] = nonce().unwrap().into();
        assert!(run.fixture_command(late).is_err());
    }
    let mut rows = Vec::<Value>::new();
    let mut direct = Vec::new();
    let prompts = [
        "橙色",
        "苹果",
        "欢迎光临",
        "早上好",
        "向日葵",
        "小猫",
        "春天",
        "蓝天",
        "下午好",
        "小狗",
        "草莓",
        "小鸟",
        "红茶",
        "香蕉",
        "西瓜",
        "雪花",
        "小鸭",
        "树叶",
        "葡萄",
        "柠檬",
        "花园",
        "石头",
        "小河",
        "星星",
        "月亮",
        "黄昏",
        "大树",
        "橘子",
        "草地",
        "兔子",
    ];
    for i in 0..=count {
        let review = i == count;
        let started = Instant::now();
        let question = format!(
            "只用中文说一遍「{}」，不要解释。",
            prompts[i % if comparison.is_some() {
                prompts.len()
            } else {
                10
            }]
        );
        let mut ask = crate::production::host::response_time::typed(
            model,
            &question,
            review,
            &s["text_timing"],
        );
        ask["host_revision"] = revision.clone();
        ask["request_id"] = nonce().unwrap().into();
        let reply = run.fixture_command(ask.clone()).unwrap();
        let generation = reply["generation"].as_u64().unwrap();
        assert_eq!(generation, i as u64 + 1);
        if review {
            let draft = wait(run, |state| {
                state["cue"]["generation"] == generation
                    && state["cue"]["state"] == "awaiting_review"
            });
            assert_eq!(draft["text_timing"]["last"], *rows.last().unwrap());
            assert!(
                run.fixture_command(change(&draft["dialogue_memory"]["revision"], 1))
                    .is_err()
            );
            thread::sleep(Duration::from_millis(500));
            run.fixture_command(
                json!({"command":"review","generation":generation,"host_revision":revision,
                "text":"欢迎光临。"}),
            )
            .unwrap();
        }
        let done = wait(run, |state| {
            state["text_timing"]["last"]["generation"] == generation
                && state["cue"]["state"] == "finished"
        });
        assert!(done["dictation_timing"].is_null());
        let row = &done["text_timing"]["last"];
        assert_eq!(row["context_limit"], limit);
        assert_eq!(
            row["context_turns"],
            if review { 0 } else { i.min(limit as usize) }
        );
        assert_eq!(done["dialogue_memory"]["turns"], (i + 1).min(count).min(6));
        let ms = row["onset_ms"].as_u64().unwrap();
        assert_eq!(row["reviewed"], review);
        assert!(row["transcription_ms"].is_null());
        assert!(ms > 0 && u128::from(ms) <= started.elapsed().as_millis() + 30);
        let total: u64 = [
            "delivery_ms",
            "first_clause_ms",
            "synthesis_ms",
            "playback_ms",
        ]
        .into_iter()
        .map(|k| row[k].as_u64().unwrap())
        .sum();
        assert_eq!(ms, total);
        if review {
            assert!(row["review_ms"].as_u64().unwrap() >= 450);
            let first: u64 = ["draft_ms", "review_ms", "resume_ms"]
                .into_iter()
                .map(|k| row[k].as_u64().unwrap())
                .sum();
            assert_eq!(row["first_clause_ms"], first);
        } else {
            direct.push(ms);
            direct.sort_unstable();
        }
        assert_eq!(row["direct_turns"], direct.len() as u64);
        assert_eq!(row["p50_ms"], direct[direct.len().div_ceil(2) - 1]);
        assert_eq!(row["p95_ms"], direct[(direct.len() * 95).div_ceil(100) - 1]);
        assert!(!row.to_string().contains(model));
        assert_eq!(run.fixture_command(ask).unwrap()["generation"], generation);
        let latest = run.fixture_command(json!({"command":"snapshot"})).unwrap();
        assert_eq!(latest["text_timing"]["last"], *row);
        rows.push(row.clone());
    }
    let state = run.fixture_command(json!({"command":"snapshot"})).unwrap();
    let state = if limit != 6 {
        run.fixture_command(change(&state["dialogue_memory"]["revision"], 6))
            .unwrap();
        let restored = run.fixture_command(json!({"command":"snapshot"})).unwrap();
        assert_eq!(restored["dialogue_memory"]["included_turns"], 6);
        assert!(restored["text_timing"]["last"].is_null());
        restored
    } else {
        state
    };
    run.fixture_command(
        json!({"command":"clear_dialogue","expected":state["dialogue_memory"]["revision"],
        "host_revision":revision}),
    )
    .unwrap();
    let reset = run.fixture_command(json!({"command":"snapshot"})).unwrap();
    assert!(reset["text_timing"]["last"].is_null());
    stop(&mut panel);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let audio =
        Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
            .args(["-v", "error", "-nostdin", "-xerror", "-i"])
            .arg(&files[0])
            .args(["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le", "-"])
            .output()
            .unwrap();
    assert!(audio.status.success());
    let samples = audio.stdout.as_chunks::<2>().0;
    let peaks: Vec<_> = rows
        .iter()
        .map(|r| {
            let start = r["onset_sample_48k"].as_u64().unwrap() as usize;
            let peak = samples[start..(start + 19200).min(samples.len())]
                .iter()
                .map(|p| i16::from_le_bytes(*p).unsigned_abs())
                .max()
                .unwrap();
            assert!(peak > 500);
            peak
        })
        .collect();
    let data = json!({"actor":actor,"context_limit":limit,"distinct_prompts":comparison.is_some(),"warm_ms":warm.as_millis(),"direct":count,"p50_ms":direct[direct.len().div_ceil(2)-1],
        "p95_ms":direct[(direct.len()*95).div_ceil(100)-1],"review_ms":rows.last().unwrap()["review_ms"],
        "decoded_peaks":peaks,"duplicate_stable":true,"clear_verified":true});
    println!("Typed question evidence {data}");
    fs::write(
        dir.join("timings.json"),
        serde_json::to_vec_pretty(&rows).unwrap(),
    )
    .unwrap();
}
