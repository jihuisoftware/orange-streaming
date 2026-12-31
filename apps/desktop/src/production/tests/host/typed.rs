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
        exercise_questions(actor, &model, count, None, Policy::Off);
    }
}

#[test]
#[ignore = "matching packaged workers, local language model and Mandarin voice"]
fn compare_operator_history_windows() {
    let model = std::env::var("ORANGE_TEST_NATIVE_MODEL").unwrap();
    for limit in [6, 2] {
        exercise_questions("orange-duck", &model, 30, Some(limit), Policy::Off);
    }
}

#[test]
#[ignore = "paired six-turn trials with a local model, packaged workers and FFmpeg"]
fn prepare_six_turn_followups() {
    let model = std::env::var("ORANGE_TEST_NATIVE_MODEL").unwrap();
    for policy in [Policy::Off, Policy::Wait] {
        exercise_questions("orange-duck", &model, 30, Some(6), policy);
    }
}

#[test]
#[ignore = "mixed foreground, protected input and idle gaps, local model and release workers"]
fn rapid_followups_yield_before_local_model_dispatch() {
    let model = std::env::var("ORANGE_TEST_NATIVE_MODEL").unwrap();
    exercise_questions("orange-duck", &model, 30, Some(6), Policy::Mixed);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Policy {
    Off,
    Wait,
    Mixed,
}

// The schedule repeats four cases on a rolling six-turn window.
// The last reviewed question deliberately arrives before the timeout.
#[derive(Default)]
struct Gaps {
    previous: Option<u64>,
    immediate: usize,
    manual: usize,
    protected: usize,
    ready: usize,
}

impl Gaps {
    fn gap(&mut self, run: &worker::Run, i: usize, review: bool) -> bool {
        let snapshot = || run.fixture_command(json!({"command":"snapshot"})).unwrap();
        let before = snapshot();
        let generation = before["cue"]["generation"].as_u64().unwrap();
        let host = &before["handoff"]["revision"];
        assert_eq!(generation, i as u64);
        let prep = &before["dialogue_memory"]["preparation"];
        assert_eq!(prep["phase"], "waiting");
        assert_eq!(prep["delay_ms"], 1500);
        assert!((1..=1500).contains(&prep["remaining_ms"].as_u64().unwrap()));
        let ticket = prep["ticket"].as_u64().unwrap();
        let skip = |ticket| json!({"command":"skip_followup","host_revision":host,"ticket":ticket});
        if let Some(old) = self.previous.replace(ticket) {
            assert_ne!(old, ticket);
            assert!(run.fixture_command(skip(old)).is_err());
            assert_eq!(
                snapshot()["dialogue_memory"]["preparation"]["ticket"],
                ticket
            );
        }
        if review || i % 4 == 3 {
            self.immediate += 1;
            return false;
        }
        if i % 4 == 1 {
            self.ready += 1;
            return true;
        }
        if i.is_multiple_of(4) {
            run.fixture_command(skip(ticket)).unwrap();
            assert!(run.fixture_command(skip(ticket)).is_err());
            self.manual += 1;
        } else {
            let answer=run.fixture_command(json!({"command":"protect_question",
                "host_revision":host,"scene_version":before["scene"]["version"],
                "renderer_pid":before["scene"]["renderer_pid"],"standby_revision":before["standby"]["revision"],
                "generation":generation,"interrupt":false})).unwrap();
            let input = answer["question_ticket"].as_u64().unwrap();
            assert_eq!(answer["interrupted"], false);
            wait(run, |v| {
                v["mix"]["question_input"]["ticket"] == input
                    && v["mix"]["question_input"]["sample_48k"].is_number()
            });
            run.fixture_command(json!({"command":"finish_question_input","ticket":input}))
                .unwrap();
            self.protected += 1;
        }
        let after = snapshot();
        let current = &after["dialogue_memory"]["preparation"];
        assert_eq!(current["phase"], "idle");
        assert_eq!(current["attempts"], prep["attempts"]);
        assert_eq!(current["skipped"], prep["skipped"].as_u64().unwrap() + 1);
        assert_eq!(after["cue"]["generation"], generation);
        assert_eq!(
            after["dialogue_memory"]["revision"],
            before["dialogue_memory"]["revision"]
        );
        assert_eq!(after["text_timing"], before["text_timing"]);
        false
    }
}

fn exercise_questions(
    actor: &str,
    model: &str,
    count: usize,
    comparison: Option<u8>,
    policy: Policy,
) {
    let prepare_next = policy != Policy::Off;
    let mixed = policy == Policy::Mixed;
    let name = if mixed {
        "mixed-6".to_owned()
    } else if prepare_next {
        "prepared-6".to_owned()
    } else {
        comparison.map_or_else(|| format!("text-{actor}"), |n| format!("context-{n}"))
    };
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
    assert_eq!(s["dialogue_memory"]["preparation"]["enabled"], false);
    if prepare_next {
        let toggle = json!({"command":"prepare_followups","host_revision":revision,"expected":previous,"enabled":true});
        run.fixture_command(toggle.clone()).unwrap();
        assert!(run.fixture_command(toggle).is_err());
    }
    let s = run.fixture_command(json!({"command":"snapshot"})).unwrap();
    assert_eq!(s["dialogue_memory"]["context_limit"], limit);
    assert_eq!(s["dialogue_memory"]["preparation"]["enabled"], prepare_next);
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
    let mut endings = Vec::new();
    let mut gaps = Gaps::default();
    let series_start = Instant::now();
    for i in 0..=count {
        let review = i == count;
        let eligible = prepare_next && i > usize::from(limit);
        let should_wait = if mixed && eligible {
            gaps.gap(run, i, review)
        } else {
            eligible && !review
        };
        let prior = if should_wait {
            let ready = wait(run, |v| {
                let p = &v["dialogue_memory"]["preparation"];
                assert_ne!(p["phase"], "failed", "failed to prepare history");
                p["phase"] == "ready" && v["cue"]["generation"] == i as u64
            });
            let p = &ready["dialogue_memory"]["preparation"];
            assert_eq!(ready["cue"]["state"], "finished");
            assert_eq!(ready["dialogue_memory"]["busy"], false);
            assert_eq!(
                p["completed"],
                if mixed {
                    gaps.ready
                } else {
                    i - usize::from(limit)
                }
            );
            assert_eq!(p["attempts"], p["completed"]);
            assert_eq!(ready["text_timing"]["last"], *rows.last().unwrap());
            Some(p["elapsed_ms"].as_u64().unwrap())
        } else {
            None
        };
        if policy == Policy::Wait && review {
            // Do not wait for the final background request to finish.
            wait(run, |v| {
                v["dialogue_memory"]["preparation"]["attempts"] == count - usize::from(limit)
            });
        }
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
        assert_eq!(row["preparation_ms"].as_u64(), prior);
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
        endings.push(
            done["cue"]["start_sample_48k"].as_u64().unwrap()
                + done["cue"]["samples"].as_u64().unwrap(),
        );
        rows.push(row.clone());
    }
    let state = run.fixture_command(json!({"command":"snapshot"})).unwrap();
    let wall_ms = series_start.elapsed().as_millis();
    let status = state["dialogue_memory"]["preparation"].clone();
    assert_eq!(status["phase"], "idle");
    if mixed {
        assert_eq!(
            (gaps.immediate, gaps.manual, gaps.protected, gaps.ready),
            (7, 6, 5, 6)
        );
        assert_eq!(status["attempts"], 6);
        assert_eq!(status["completed"], 6);
        assert_eq!(status["skipped"], 18);
        assert_eq!(status["cancelled"], 0);
    } else if prepare_next {
        assert_eq!(status["attempts"], 24);
        assert_eq!(status["completed"], 23);
        assert_eq!(status["cancelled"], 1);
    } else {
        assert_eq!(status["attempts"], 0);
    }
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
    assert_eq!(reset["dialogue_memory"]["preparation"]["enabled"], false);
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
    // The scene has no other sound. Inspect the interior of every
    // preparation interval, clear of AAC edges and the next reply.
    let mut quiet = Vec::new();
    for (i, row) in rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r["preparation_ms"].is_number())
    {
        let start = endings[i - 1] as usize + 9600;
        let end = row["onset_sample_48k"].as_u64().unwrap() as usize - 9600;
        if end > start {
            let high = samples[start..end]
                .iter()
                .map(|p| i16::from_le_bytes(*p).unsigned_abs())
                .max()
                .unwrap();
            assert!(high <= 8, "unexpected speech during preparation");
            quiet.push(high);
        }
    }
    if mixed {
        assert_eq!(quiet.len(), gaps.ready);
    }
    let data = json!({"actor":actor,"rapid":gaps.immediate,"manual_skips":gaps.manual,"protected_holds":gaps.protected,"quiet_peaks":quiet,"series_ms":wall_ms,"preparation":status,"context_limit":limit,"distinct_prompts":comparison.is_some(),"warm_ms":warm.as_millis(),"direct":count,"p50_ms":direct[direct.len().div_ceil(2)-1],
        "p95_ms":direct[(direct.len()*95).div_ceil(100)-1],"review_ms":rows.last().unwrap()["review_ms"],
        "decoded_peaks":peaks,"duplicate_stable":true,"clear_verified":true});
    println!("Typed question evidence {data}");
    fs::write(
        dir.join("report.json"),
        serde_json::to_vec_pretty(&data).unwrap(),
    )
    .unwrap();
    fs::write(
        dir.join("timings.json"),
        serde_json::to_vec_pretty(&rows).unwrap(),
    )
    .unwrap();
}
