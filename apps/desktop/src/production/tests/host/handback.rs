//! Use the real presenter, transport and receivers. The parked cursor must
//! never become the first words spoken on a selected return.
use super::*;
use orange_program::video::Rate;
use std::path::Path;

fn check_audio(file: &Path, a: u64, b: u64) -> Value {
    let out =
        Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(file)
            .args(["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le", "pipe:1"])
            .output()
            .unwrap();
    assert!(out.status.success() && out.stderr.is_empty());
    let samples = out.stdout.as_chunks::<2>().0;
    let peak = |from: u64, to: u64| {
        samples[from as usize..to as usize]
            .iter()
            .map(|v| i16::from_le_bytes(*v).unsigned_abs())
            .max()
            .unwrap()
    };
    let before = peak(0, a - 9600);
    let during = peak(a + 12000, b - 12000);
    let after = peak(b + 12000, samples.len() as u64);
    assert!(
        before > 250 && during < 35 && after > 250,
        "before {before} held {during} after {after}"
    );
    json!({"samples":samples.len(),"before":before,"held":during,"after":after})
}

#[test]
#[ignore = "packaged media and avatar workers, Mandarin voice, isolated storage and FFmpeg"]
fn studio_prepares_and_returns_to_a_selected_product_without_replaying_the_old_line() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let (dir, _, mut p) = prepare(&format!("host-return-{}", rate.fps()));
        let _cleanup = background::Cleanup;
        let mut editor =
            Editor::with_assets(Deck::default(), Ok(ImageStore::new(&dir))).independent();
        let asset = orange_avatar::Asset::Builtin {
            id: "orange-duck".into(),
        };
        editor.select_actor(&asset, "Host");
        let file = dir.join("presenter.json");
        let plan = json!({"version":1,"name":"小橘","opening":"","sheet":{"show_captions":true,"items":[
            {"title":"开场","text":"欢迎来到今天的橘子直播间，我们先介绍一下今天的节目。".repeat(5)},
            {"title":"旧话题","text":"这一段将由现场主持人决定是否跳过。"},
            {"kind":"product","title":"试播杯","text":"现在请看这只橙色的杯子，杯身和杯盖都可以单独清洗。".repeat(4)}
        ]}});
        fs::write(&file, plan.to_string()).unwrap();
        p.host_profile(&dir);
        p.host.enabled = true;
        let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
        let addrs = ports
            .each_ref()
            .map(|port| port.local_addr().unwrap().to_string());
        drop(ports);
        let mut wide = listen(&dir, &addrs[0], "wide");
        let mut tall = listen(&dir, &addrs[1], "tall");
        p.profile.rate = rate;
        p.destinations = vec![
            destination(&addrs[0], Canvas::Landscape),
            destination(&addrs[1], Canvas::Portrait),
        ];
        p.open = true;
        begin(&mut p, &editor);
        let initial = wait(current(&p), |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 650
                && s["destinations"]
                    .as_array()
                    .is_some_and(|ds| ds.len() == 2 && ds.iter().all(|d| d["state"] == "sending"))
        });
        let mut scene = Scene::new(3, "Presenter".into());
        scene
            .add(Input::Avatar {
                digest: asset.content_digest().unwrap().into(),
            })
            .unwrap();
        current(&p)
            .fixture_command(
                json!({"command":"take_scene","expected":0,"scene":scene,"captures":{}}),
            )
            .unwrap();
        let first = wait(current(&p), |s| {
            s["rundown"]["state"] == "playing" && cursor(s) > 72000
        });
        let saved = fs::read(&file).unwrap();
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let click = |p: &mut Panel, e: &mut Editor, label: &str| {
            preload::click_in(&ctx, p, e, label, &["studio-check"])
        };
        press(&mut p, &mut editor, egui::Key::F7, true);
        let frozen = held(&p, true);
        let old = cursor(&frozen);
        let expected = frozen["handoff"]["revision"].as_u64().unwrap();
        let rev = frozen["rundown"]["revision"].as_u64().unwrap();
        let submit = |r: &worker::Run, host: u64, revision: u64, index: usize| {
            r.fixture_command(
            json!({"command":"script_return","expected":host,"revision":revision,"index":index,"play":true}))
        };
        assert!(submit(current(&p), expected, rev, 2).is_err());
        click(&mut p, &mut editor, "选择交还段落");
        click(&mut p, &mut editor, "预备第 3 段 · 试播杯");
        let prepared = wait(current(&p), |s| {
            let plan = &s["rundown"]["handback"];
            assert_ne!(plan["state"], "failed");
            plan["index"] == 2 && plan["state"] == "ready"
        });
        let fresh = prepared["rundown"]["revision"].as_u64().unwrap();
        assert_eq!(fresh, rev + 1);
        assert_eq!(prepared["handoff"]["revision"], expected);
        assert!(submit(current(&p), expected, rev, 2).is_err());
        assert!(submit(current(&p), expected, fresh, 1).is_err());
        assert!(submit(current(&p), expected + 1, fresh, 2).is_err());
        thread::sleep(Duration::from_millis(920));
        let still = current(&p).state().snapshot;
        assert_eq!(still["handoff"]["human"], true);
        assert_eq!(still["rundown"]["index"], 0);
        assert_eq!(cursor(&still), old);
        click(&mut p, &mut editor, "交还并从本段开头播出");
        let back = held(&p, false);
        assert_eq!(back["rundown"]["index"], 2);
        assert!(back["rundown"]["handback"].is_null());
        assert!(submit(current(&p), expected, fresh, 2).is_err());
        let active = wait(current(&p), |s| {
            s["rundown"]["state"] == "playing" && cursor(s) > 86400
        });
        let sample = active["rundown"]["sample_48k"].as_u64().unwrap();
        let first_sample = sample + rate.samples() as u64 - cursor(&active);
        assert_eq!(first_sample, stamp(&back));
        assert_eq!(
            active["scene"]["renderer_pid"],
            first["scene"]["renderer_pid"]
        );
        assert_eq!(active["recording"]["run"], first["recording"]["run"]);
        for i in 0..2 {
            assert_eq!(
                initial["destinations"][i]["connection"],
                active["destinations"][i]["connection"]
            );
            assert_eq!(active["destinations"][i]["state"], "sending");
        }
        assert_eq!(fs::read(file).unwrap(), saved);
        stop(&mut p);
        finish(&mut wide);
        finish(&mut tall);
        let history = orange_sessions::record(
            &background::root(),
            1,
            initial["session_id"].as_str().unwrap(),
        )
        .unwrap();
        let selected = history
            .events
            .iter()
            .filter(|(_, _, kind, detail)| {
                kind == "script" && detail.starts_with("return_selected · 3 ·")
            })
            .count();
        assert_eq!(selected, 1);
        assert_eq!(history.recordings.len(), 1);
        assert!(history.recordings[0].complete);
        let outputs = [
            dir.join("wide.flv"),
            dir.join("tall.flv"),
            PathBuf::from(&history.recordings[0].path),
        ]
        .map(|path| check_audio(&path, stamp(&frozen), stamp(&back)));
        eprintln!(
            "Studio return evidence {}",
            json!({"fps":rate.fps(),"held_cursor":old,"takeover":stamp(&frozen),
            "returned":stamp(&back),"first_selected_sample":first_sample,"segment":3,"selected_events":selected,
            "same_connections":true,"same_renderer":true,"notebook_unchanged":true,"rejected_requests":5,"outputs":outputs})
        );
    }
}
