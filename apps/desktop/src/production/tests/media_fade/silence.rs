//! Listen to the published files independently. A silent stream must not
//! implicate the private recorder, even when the studio desk is detached.
use super::*;
use orange_program::mix::{
    Levels,
    silence::{Bus, Event as Notice, Kind},
};

fn watch(s: &Value) -> &Value {
    &s["mix"]["silence_watch"]
}

fn route(p: &Panel, s: &Value, stream: bool, record: bool, mute: bool) -> Value {
    let mut levels: Levels = serde_json::from_value(s["mix"]["levels"].clone()).unwrap();
    levels.routes.stream.programme = stream;
    levels.routes.recording.programme = record;
    levels.mute_all = mute;
    let expected = s["mix"]["version"].as_u64().unwrap();
    active(p)
        .fixture_command(json!({"command":"set_levels","expected":expected,"levels":levels}))
        .unwrap();
    wait(active(p), |s| s["mix"]["applied_version"] == expected + 1)
}

fn loudness(s: &Value, bus: &str) -> orange_program::mix::loudness::Reading {
    serde_json::from_value(s["mix"]["outputs"][bus]["loudness"].clone()).unwrap()
}

// Compare the independently decoded AAC to the worker's pre-encode mix.
// Packet padding and the first stream keyframe can move a gating block.
fn decoded_lufs(file: &Path) -> f64 {
    let output =
        Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
            .args(["-nostdin", "-v", "error", "-xerror", "-i"])
            .arg(file)
            .args([
                "-vn",
                "-af",
                "ebur128=metadata=1,ametadata=print:key=lavfi.r128.I:file=-",
                "-f",
                "null",
                "-",
            ])
            .output()
            .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix("lavfi.r128.I="))
        .unwrap()
        .parse()
        .unwrap()
}

fn verify(file: &Path, origin: u64, private: bool, markers: [u64; 3]) -> Value {
    measure_file(file, |pcm| {
        let peak = |start: u64| {
            let a = (start + 24000 - origin) as usize;
            let b = (start + 96000 - origin) as usize;
            pcm[a..b].iter().map(|v| v.unsigned_abs()).max().unwrap()
        };
        let peaks = markers.map(peak);
        let (quiet, audible) = if private { (1, 0) } else { (0, 1) };
        assert!(
            peaks[quiet] < 30 && peaks[audible] > 2000 && peaks[2] < 30,
            "{peaks:?}"
        );
        json!({"private":private,"peaks":peaks})
    })
}

#[test]
#[ignore = "isolated desk, packaged media worker and FFmpeg loopback receivers"]
fn sustained_silence_is_scoped_to_each_bus_and_logged_without_a_desk() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let (dir, _, mut p) = prepare(&format!("silence-{}", rate.fps()));
        let _cleanup = background::Cleanup;
        let mut desk = PlacementDesk::with_deck(&background::root(), source(&dir));
        ready(&mut desk);
        let leases = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
        let [a, b] = leases
            .each_ref()
            .map(|s| s.local_addr().unwrap().to_string());
        drop(leases);
        let mut wide = listen(&dir, &a, "wide");
        let mut tall = listen(&dir, &b, "tall");
        p.profile.rate = rate;
        p.destinations = vec![
            destination(&a, Canvas::Landscape),
            destination(&b, Canvas::Portrait),
        ];
        p.open = true;
        begin(&mut p, &desk.editor);
        let before = wait(active(&p), |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 800
                && s["destinations"]
                    .as_array()
                    .is_some_and(|ds| ds.len() == 2 && ds.iter().all(|v| v["state"] == "sending"))
        });
        let session = before["session_id"].as_str().unwrap();
        assert_eq!(watch(&before)["stream"]["phase"], "off");
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let click = |p: &mut Panel, desk: &mut PlacementDesk, label: &str| {
            preload::click_in(&ctx, p, &mut desk.editor, label, &["studio-check"]);
        };
        click(&mut p, &mut desk, "无声提醒");
        click(&mut p, &mut desk, "3 秒");
        let enabled = wait(active(&p), |s| watch(s)["revision"] == 1);
        assert_eq!(watch(&enabled)["stream"]["seconds"], 3);
        let record = json!({"command":"silence_watch","edit":{"expected":1,"bus":"recording","action":"set","seconds":3}});
        active(&p).fixture_command(record.clone()).unwrap();
        assert!(active(&p).fixture_command(record).is_err());
        let started = wait(active(&p), |s| watch(s)["recording"]["phase"] == "audible");
        assert_eq!(started["mix"]["version"], before["mix"]["version"]);
        let quiet = route(&p, &started, false, true, false);
        let first = quiet["mix"]["applied_sample"].as_u64().unwrap();
        background::detach(&mut p);
        drop(p);
        thread::sleep(Duration::from_millis(3400));
        let mut p = background::reopen(&mut desk.editor);
        p.open = true;
        let alert = wait(active(&p), |s| watch(s)["stream"]["phase"] == "alert");
        assert_eq!(alert["session_id"], session);
        assert_eq!(watch(&alert)["recording"]["phase"], "audible");
        let private = loudness(&alert, "recording");
        let public = loudness(&alert, "stream");
        assert_eq!(private.tenths, public.tenths);
        assert!(private.tenths >= loudness(&before, "recording").tenths + 30);
        assert_eq!(public.momentary, None);
        assert!(private.momentary.is_some() && private.short.is_some());
        assert!(public.integrated.is_some());
        assert!(crate::production::dashboard::headline(&alert).1);
        click(&mut p, &mut desk, "知道了 · 推流");
        let ack = wait(active(&p), |s| {
            watch(s)["stream"]["phase"] == "acknowledged"
        });
        assert!(
            !crate::production::dashboard::headline(&ack)
                .0
                .contains("混音无声")
        );
        let split = route(&p, &ack, true, false, false);
        let second = split["mix"]["applied_sample"].as_u64().unwrap();
        let warning = wait(active(&p), |s| watch(s)["recording"]["phase"] == "alert");
        assert_eq!(watch(&warning)["stream"]["phase"], "audible");
        assert!(loudness(&warning, "stream").momentary.is_some());
        assert_eq!(loudness(&warning, "recording").momentary, None);
        assert!(
            active(&p)
                .fixture_command(json!({"command":"silence_watch","edit":{
            "expected":3,"bus":"stream","action":"acknowledge","incident":1}}))
                .is_err()
        );
        route(&p, &warning, true, true, false);
        let recovered = wait(active(&p), |s| watch(s)["recording"]["phase"] == "audible");
        let muted = route(&p, &recovered, true, true, true);
        let hold = muted["mix"]["applied_sample"].as_u64().unwrap();
        let done = wait(active(&p), |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or_default()
                > muted["recording"]["duration_ms"].as_u64().unwrap() + 3300
        });
        for key in ["stream", "recording"] {
            assert_eq!(watch(&done)[key]["phase"], "muted");
            let r = loudness(&done, key);
            assert_eq!((r.momentary, r.short), (None, None));
            assert!(r.integrated.is_some() && r.max_short.is_some());
            assert_eq!(watch(&done)[key]["incidents"], 1);
        }
        for i in 0..2 {
            assert_eq!(
                done["destinations"][i]["connection"],
                before["destinations"][i]["connection"]
            );
            assert_eq!(done["destinations"][i]["quality"]["retries"], 0);
        }
        stop(&mut p);
        finish(&mut wide);
        finish(&mut tall);
        let files = movies(&dir);
        assert_eq!(files.len(), 1);
        let origin = |i: usize| {
            before["destinations"][i]["source_origin_ms"]
                .as_u64()
                .unwrap()
                * 48
        };
        let markers = [first, second, hold];
        let outputs = [
            verify(&dir.join("wide.flv"), origin(0), false, markers),
            verify(&dir.join("tall.flv"), origin(1), false, markers),
            verify(&files[0], 0, true, markers),
        ];
        let mut log = vec![];
        orange_sessions::export(&background::root(), 1, session, &mut log).unwrap();
        let text = std::str::from_utf8(&log).unwrap();
        assert!(!text.contains("studio-check"));
        let reports = text
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .filter_map(|row| row.get("mix_loudness").cloned())
            .map(|v| serde_json::from_value::<orange_program::mix::loudness::Report>(v).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(reports.len(), 1);
        let report = reports[0];
        assert!(report.valid() && report.finished);
        assert!(report.stream.tenths >= loudness(&done, "stream").tenths);
        let decoded = [
            decoded_lufs(&dir.join("wide.flv")),
            decoded_lufs(&dir.join("tall.flv")),
            decoded_lufs(&files[0]),
        ];
        for (v, r) in decoded
            .into_iter()
            .zip([report.stream, report.stream, report.recording])
        {
            assert!(
                (v - f64::from(r.integrated.unwrap()) / 10.).abs() < 0.7,
                "{decoded:?} {report:?}"
            );
        }
        eprintln!(
            "Loudness evidence {}",
            json!({"fps":rate.fps(),"report":report,"decoded":decoded,"during_detach":{"stream":public,"recording":private}})
        );
        let events: Vec<Notice> = text
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .filter_map(|v| v.get("silence_watch").cloned())
            .map(|v| serde_json::from_value(v).unwrap())
            .collect();
        assert_eq!(events.len(), 5, "{events:?}");
        for (bus, at) in [(Bus::Stream, first), (Bus::Recording, second)] {
            let rows = events.iter().filter(|e| e.bus == bus).collect::<Vec<_>>();
            assert!(rows.iter().all(|e| e.valid() && e.since_48k == at));
            assert_eq!(rows[0].kind, Kind::Opened);
            assert_eq!(rows[0].at_48k, at + 144000);
            assert_eq!(rows.last().unwrap().kind, Kind::Recovered);
            if bus == Bus::Stream {
                assert_eq!(rows[1].kind, Kind::Acknowledged);
            }
        }
        eprintln!(
            "Silence watch evidence {}",
            json!({"fps":rate.fps(),"markers":markers,"events":events,
            "outputs":outputs,"same_connections":true,"background":true,"mute_suppressed":true})
        );
    }
}
