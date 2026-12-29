//! Exercise the real mixer, shared synthetic capture process, AAC encoder,
//! local recorder and two independent RTMP receivers without device access.
use super::*;
mod timer;
use crate::mixer::{Mixer, Port};
use orange_program::mix::input_mute::{
    Edit as MuteEdit, Event as MuteEvent, Input, Status as MuteStatus,
};

fn reading(mixer: &Mixer) -> MuteStatus {
    let value = mixer.snapshot();
    let s: MuteStatus = serde_json::from_value(value["input_mute"].clone()).unwrap();
    assert!(s.valid());
    s
}
// Take each 600 ms measurement after 200 ms of settling. Wait for
// one full second on the actual programme clock before the next edit.
// A wall-clock sleep can end early relative to a busy software encoder.
async fn hold_window(mixer: &Mixer, start: u64) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while reading(mixer).through_48k < start + 48000 {
        assert!(
            Instant::now() < deadline,
            "programme clock stalled after {start}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
fn unlock(mixer: &Mixer, input: Input, mix: u64) -> MuteEdit {
    let s = reading(mixer);
    MuteEdit::Release {
        input,
        revision: s.revision(),
        gate: 0,
        mix,
        through_48k: s.through_48k,
    }
}
fn send_mute(room: &Room, stop: &watch::Sender<bool>, edit: MuteEdit) -> Value {
    let cmd = serde_json::from_value(json!({"command":"input_mute","edit":edit})).unwrap();
    crate::control(cmd, room, stop, 0)
}
async fn change_mute(room: &Room, stop: &watch::Sender<bool>, edit: MuteEdit) -> MuteEvent {
    let expected = reading(&room.mixer).revision() + 1;
    assert_eq!(send_mute(room, stop, edit)["input_mute_requested"], true);
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        let s = reading(&room.mixer);
        if s.revision() == expected && !s.pending {
            let event = s.last.unwrap();
            assert!(event.sample_48k.is_multiple_of(1920));
            hold_window(&room.mixer, event.sample_48k).await;
            return event;
        }
        assert!(Instant::now() < deadline, "{s:?}");
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
}

async fn applied(mixer: &Mixer, version: u64) -> u64 {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let s = mixer.snapshot();
        if s["applied_version"] == version {
            assert!(!s.to_string().contains("test-only-private-input"));
            let sample = s["applied_sample"].as_u64().unwrap();
            assert!(sample.is_multiple_of(1920));
            hold_window(mixer, sample).await;
            return sample;
        }
        assert!(Instant::now() < deadline, "{s}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
fn peaks(file: &Path, origin: u64, marks: &[u64], expected: &[bool]) -> Vec<u16> {
    let out = tool("ffmpeg")
        .args(["-v", "error", "-xerror", "-i"])
        .arg(file)
        .args(["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le", "-"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let mut peaks = vec![];
    for (mark, audible) in marks.iter().zip(expected) {
        let start = (*mark - origin) as usize + 9600;
        let pcm = &out.stdout[2 * start..2 * (start + 28800)];
        let peak = pcm
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b).unsigned_abs())
            .max()
            .unwrap();
        peaks.push(peak);
        assert!(
            if *audible {
                (1000..18000).contains(&peak)
            } else {
                peak < 10
            },
            "unexpected audio {}: {peaks:?}",
            file.display()
        );
    }
    peaks
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "synthetic hot switching with real shared capture, native AAC, two local FFmpeg receivers"]
async fn switch_live_inputs_without_crossing_buses() {
    exercise(Trial::Switch).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "synthetic inputs, two loopback receivers, AAC and MP4"]
async fn question_input_locks_are_audible_only_after_separate_releases() {
    exercise(Trial::Question).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "synthetic shared mic and system sources, native AAC and two local receivers"]
async fn live_microphone_compression_isolated_from_system_recording() {
    exercise(Trial::Compression).await;
}

enum Trial {
    Switch,
    Question,
    Compression,
    Timer,
}
async fn exercise(trial: Trial) {
    let question = matches!(trial, Trial::Question);
    let compress = matches!(trial, Trial::Compression);
    let timed = matches!(trial, Trial::Timer);
    let tmp = tempfile::tempdir().unwrap();
    let root =
        PathBuf::from(std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE").unwrap()).join(format!(
            "inputs-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
    std::fs::create_dir(&root).unwrap();
    let db = tmp.path().join("history");
    let Fixture {
        room,
        rec,
        mut journal,
        id,
        mut sinks,
    } = setup(&root, &db, None);
    let scope = orange_capture::Scope::new(
        &format!(
            "{:032x}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ),
        PathBuf::from(std::env::var_os("ORANGE_TEST_PROGRAM_WORKER").unwrap()),
    );
    let mut levels = orange_program::mix::Levels::default();
    levels.programme.muted = true;
    levels.microphone.percent = 30;
    levels.system.percent = 30;
    levels.routes.stream.system = false;
    levels.routes.recording.microphone = false;
    levels.routes.monitor.system = false;
    levels.routes.monitor.microphone = false;
    let mixer = &room.mixer;
    mixer.set(0, levels).unwrap();
    let mut record = spec(&root);
    record.segment_seconds = 60;
    record.container = Container::Mp4;
    rec.start(record).unwrap();
    let (stop, rx) = watch::channel(false);
    let producer = tokio::spawn(crate::native::run(room.clone(), rx));
    until(&rec, |s| {
        s["duration_ms"].as_u64().unwrap_or_default() >= 1800
    })
    .await;
    let mut marks = vec![];
    marks.push(applied(mixer, mixer.test_probe(1, Port::Microphone, &scope, false)).await);
    marks.push(applied(mixer, mixer.test_probe(2, Port::System, &scope, false)).await);
    let both = mixer.snapshot();
    assert!(both["microphone"]["instance"].is_u64());
    assert_eq!(both["microphone"]["instance"], both["system"]["instance"]);
    assert_eq!(
        mixer.switch_input(3, Port::Microphone, Some("test-only-private-input".into())),
        Err("audio input already active")
    );
    let listener = mixer.monitor().unwrap();
    assert_eq!(
        listener.loopback.as_deref(),
        Some("test-only-private-input")
    );
    drop(listener);
    marks.push(applied(mixer, mixer.test_probe(3, Port::System, &scope, true)).await);
    assert_eq!(mixer.snapshot()["input_change"]["state"], "timeout");
    marks.push(
        applied(
            mixer,
            mixer.switch_input(4, Port::Microphone, None).unwrap(),
        )
        .await,
    );
    marks.push(applied(mixer, mixer.disconnect()).await);
    assert!(mixer.monitor().unwrap().loopback.is_none());
    marks.push(applied(mixer, mixer.test_probe(6, Port::Microphone, &scope, false)).await);
    // Stream carries just the mic and recording just the system input.
    // A master mute would incorrectly silence the other bus as well.
    marks.push(applied(mixer, mixer.test_probe(7, Port::System, &scope, false)).await);
    let mut events = vec![];
    let mut mark = |e: MuteEvent| {
        events.push(e);
        e.sample_48k
    };
    marks.push(mark(
        change_mute(
            &room,
            &stop,
            MuteEdit::Mute {
                input: Input::Microphone,
            },
        )
        .await,
    ));
    marks.push(mark(
        change_mute(&room, &stop, MuteEdit::Mute { input: Input::Both }).await,
    ));
    let stale = unlock(mixer, Input::Microphone, 8);
    levels.microphone.percent = 33;
    levels.system.percent = 34;
    marks.push(applied(mixer, mixer.set(8, levels).unwrap()).await);
    assert_eq!(
        send_mute(&room, &stop, stale)["error"],
        "input mute changed"
    );
    marks.push(
        applied(
            mixer,
            mixer.switch_input(9, Port::Microphone, None).unwrap(),
        )
        .await,
    );
    marks.push(applied(mixer, mixer.test_probe(10, Port::Microphone, &scope, false)).await);
    assert!(reading(mixer).locks().holds(Input::Both));
    let first = unlock(mixer, Input::Microphone, 11);
    marks.push(mark(change_mute(&room, &stop, first).await));
    assert_eq!(
        send_mute(&room, &stop, first)["error"],
        "input mute changed"
    );
    marks.push(mark(
        change_mute(&room, &stop, MuteEdit::Mute { input: Input::Both }).await,
    ));
    marks.push(mark(
        change_mute(&room, &stop, unlock(mixer, Input::System, 11)).await,
    ));
    marks.push(mark(
        change_mute(&room, &stop, unlock(mixer, Input::Microphone, 11)).await,
    ));
    assert_eq!(mixer.snapshot()["version"], 11);
    assert!(
        mixer.snapshot()["system"]["active"] == true
            && mixer.snapshot()["microphone"]["active"] == true
    );
    if question {
        // Start from two audible sources. Use the same mixer entry point
        // as protected voice input, with no physical microphone or model.
        let (_, ticket) = mixer.protect_question(|| Some(8)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let at = loop {
            let q: orange_program::mix::input_mute::Question =
                serde_json::from_value(mixer.snapshot()["question_input"].clone()).unwrap();
            if q.confirmed(ticket, reading(mixer)) {
                break q.sample_48k.unwrap();
            }
            assert!(Instant::now() < deadline);
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        let event = reading(mixer).last.unwrap();
        assert_eq!(event.sample_48k, at);
        marks.push(mark(event));
        for input in [Input::Microphone, Input::System] {
            assert_eq!(
                send_mute(&room, &stop, unlock(mixer, input, 11))["error"],
                "question input busy"
            );
        }
        hold_window(mixer, at).await;
        assert!(mixer.finish_question(ticket));
        let s = reading(mixer);
        assert!(s.locks().holds(Input::Both));
        marks.push(s.through_48k);
        hold_window(mixer, s.through_48k).await;
        marks.push(mark(
            change_mute(&room, &stop, unlock(mixer, Input::System, 11)).await,
        ));
        marks.push(mark(
            change_mute(&room, &stop, unlock(mixer, Input::Microphone, 11)).await,
        ));
    }
    if timed {
        let (audit, changed) = timer::contributions(&room, &stop, levels).await;
        for (i, event) in audit.into_iter().enumerate() {
            if i == 3 {
                marks.push(changed);
            }
            marks.push(mark(event));
        }
    }
    let mut reductions = vec![];
    if compress {
        // Both inputs carry the same synthetic sample counter. The two
        // receivers get mic only, and the recording gets system audio only.
        for active in [false, true, false] {
            levels.effects.mic_compressor = active.then_some(orange_program::mix::Compressor {
                threshold_db: -18,
                ratio: 3,
                attack_ms: 5,
                release_ms: 900,
            });
            let old = mixer.snapshot()["version"].as_u64().unwrap();
            marks.push(applied(mixer, mixer.set(old, levels).unwrap()).await);
            let state = mixer.snapshot();
            let meters = &state["outputs"];
            let db = meters["stream"]["mic_compression_db10"].as_u64().unwrap();
            assert_eq!(meters["recording"]["mic_compression_db10"], 0);
            assert_eq!(meters["monitor"]["mic_compression_db10"], 0);
            if active {
                assert!((50..=120).contains(&db), "{db}");
            } else {
                assert_eq!(db, 0);
            }
            reductions.push(db);
        }
    }
    let end = monitor::snapshot(false, None);
    stop.send_replace(true);
    producer.await.unwrap();
    rec.finish();
    journal.close("operator_stop").unwrap();
    tokio::task::spawn_blocking(move || scope.wait_audio_probe_released(Duration::from_secs(5)))
        .await
        .unwrap()
        .unwrap();
    for sink in &mut sinks {
        let end = Instant::now() + Duration::from_secs(10);
        while sink.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < end);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(sink.0.wait().unwrap().success());
    }
    let report = orange_sessions::record(&db, 1, &id).unwrap();
    assert_eq!(report.lost, 0);
    assert_eq!(report.recordings.len(), 1);
    assert!(report.recordings[0].complete);
    let local = Path::new(&report.recordings[0].path);
    let mut recorded = vec![
        false, true, true, true, false, false, true, true, false, false, false, false, false,
        false, true, true,
    ];
    let mut public = vec![
        true, true, true, false, false, true, true, false, false, false, false, false, true, false,
        false, true,
    ];
    if question {
        recorded.extend([false, false, true, true]);
        public.extend([false, false, false, true]);
    }
    if compress {
        recorded.extend([true; 3]);
        public.extend([true; 3]);
    }
    if timed {
        // First window sends only to the stream. Swap the routes while
        // locked and check a second window only on the recording.
        recorded.extend([true, true, true, false, true, false]);
        public.extend([false, true, false, true, true, true]);
    }
    assert_eq!(marks.len(), recorded.len());
    assert!(marks.windows(2).all(|p| p[1] >= p[0] + 48000), "{marks:?}");
    let mut stats = json!({"marks":marks,"file_frames":decode(local),"file_peaks":peaks(local,0,&marks,&recorded),
        "events":events,"stale_mix_rejected":true,"duplicate_release_rejected":true,"devices_active":true});
    for d in end["destinations"].as_array().unwrap() {
        let name = d["destination"].as_str().unwrap();
        let file = root.join(format!("{name}.flv"));
        let origin = d["source_origin_ms"].as_u64().unwrap() * 48;
        assert_eq!(d["quality"]["retries"], 0);
        stats[name] = json!({"frames":decode(&file),"audio":check_healthy_audio(&file),"peaks":peaks(&file,origin,&marks,&public)});
    }
    if compress {
        let last_three = |v: &Value| {
            let values = v.as_array().unwrap();
            std::array::from_fn::<_, 3, _>(|i| values[values.len() - 3 + i].as_u64().unwrap())
        };
        let system = last_three(&stats["file_peaks"]);
        assert!(system.iter().all(|n| *n > 6500), "{system:?}");
        let mut microphones = vec![];
        for d in end["destinations"].as_array().unwrap() {
            let name = d["destination"].as_str().unwrap();
            let peaks = last_three(&stats[name]["peaks"]);
            assert!(
                peaks[0] > 6500 && peaks[1] < 6000 && peaks[2] > 6500,
                "{peaks:?}"
            );
            microphones.push(peaks);
        }
        assert_eq!(microphones.len(), 2);
        eprintln!(
            "Microphone compression evidence {}",
            json!({
                "version":env!("CARGO_PKG_VERSION"),"stream_peaks":microphones,
                "recorded_system_peaks":system,"stream_db10":reductions,
                "mic_not_recorded":true,"system_not_published":true,
                "stages_48k":&marks[marks.len()-3..],"shared_source":true
            })
        );
    }
    let mut export = vec![];
    orange_sessions::export(&db, 1, &id, &mut export).unwrap();
    let text = String::from_utf8(export).unwrap();
    assert!(!text.contains("test-only-private-input") && !text.contains("127.0.0.1"));
    assert_eq!(text.matches("audio_input").count(), 8);
    let exported = text
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter_map(|v| serde_json::from_value::<MuteEvent>(v["input_mute"].clone()).ok())
        .collect::<Vec<_>>();
    assert_eq!(exported, events);
    stats["export_matches"] = true.into();
    assert!(text.contains("切换超时") && text.contains("audio_clock"));
    std::fs::write(root.join("diagnostics.jsonl"), text).unwrap();
    std::fs::write(
        root.join("result.json"),
        serde_json::to_vec_pretty(&stats).unwrap(),
    )
    .unwrap();
    if timed {
        assert!(exported.iter().all(|e| {
            !serde_json::to_value(e)
                .unwrap()
                .to_string()
                .contains("instance")
        }));
        let from = marks.len() - 6;
        eprintln!(
            "Timed mic evidence {}",
            json!({
                "events":&events[events.len()-5..],
                "ms_on_stream":(marks[from+2]-marks[from+1])/48,
                "ms_on_recording":(marks[from+5]-marks[from+4])/48,
                "stream_peaks":[&stats["wide"]["peaks"].as_array().unwrap()[from..],&stats["tall"]["peaks"].as_array().unwrap()[from..]],
                "recording_peaks":&stats["file_peaks"].as_array().unwrap()[from..],
                "frames":[stats["wide"]["frames"],stats["tall"]["frames"],stats["file_frames"]],
                "retries":0,"export_matches":true,"stale_denied":true,"lost":report.lost
            })
        );
    } else if question {
        stats["releases_blocked"] = true.into();
        stats["held_after_finish"] = true.into();
        eprintln!("Protected input evidence {stats}");
    } else {
        eprintln!("Input mute evidence {stats}");
    }
}
