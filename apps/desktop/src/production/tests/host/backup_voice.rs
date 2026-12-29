use super::*;

/// Simulate the completed file picker with a real WAV, then drive all
/// consent and transport actions through the studio while it is on air.
#[test]
#[ignore = "packaged studio and avatar worker, FFmpeg, temporary profile"]
fn studio_backup_is_single_use_and_stays_private_until_triggered() {
    let (dir, _, mut p) = prepare("studio-backup");
    let _cleanup = background::Cleanup;
    let asset = orange_avatar::Asset::Builtin {
        id: "orange-duck".into(),
    };
    let mut editor = Editor::with_assets(Deck::default(), Ok(ImageStore::new(&dir))).independent();
    editor.select_actor(&asset, "Host");
    let notebook = json!({"version":1,"name":"小橘","opening":"","sheet":{"show_captions":true}});
    fs::write(dir.join("presenter.json"), notebook.to_string()).unwrap();
    p.host_profile(&dir);
    p.host.enabled = true;
    p.open = true;
    begin(&mut p, &editor);
    wait(current(&p), |s| s["scene"]["version"] == 0);
    let mut scene = Scene::new(2, "Host".into());
    scene
        .add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
    current(&p)
        .fixture_command(json!({"command":"take_scene","expected":0,"scene":scene,"captures":{}}))
        .unwrap();
    let before = wait(current(&p), |s| {
        s["scene"]["renderer_pid"].is_number()
            && s["recording"]["duration_ms"]
                .as_u64()
                .is_some_and(|m| m > 900)
    });
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let click = |panel: &mut Panel, e: &mut Editor, label: &str| {
        preload::click_in(&ctx, panel, e, label, &[])
    };
    click(&mut p, &mut editor, "备用录音");
    crate::production::backup_voice::tests::load_sample(&mut p.backup_voice, &dir);
    click(&mut p, &mut editor, "确认预载录音");
    assert_eq!(current(&p).state().snapshot["backup_voice"]["samples"], 0);
    click(&mut p, &mut editor, "我已试听并确认这段录音可以公开播出");
    click(&mut p, &mut editor, "确认预载录音");
    let loaded = wait(current(&p), |s| s["backup_voice"]["samples"] == 76800);
    assert_eq!(loaded["backup_voice"]["automatic"], false);
    thread::sleep(Duration::from_millis(450));
    assert_eq!(
        current(&p).state().snapshot["backup_voice"]["generation"],
        before["backup_voice"]["generation"]
    );
    click(&mut p, &mut editor, "播出备用录音");
    let done = wait(current(&p), |s| {
        s["cue"]["state"] == "finished" && s["cue"]["samples"] == 76800
    });
    assert_eq!(done["backup_voice"]["samples"], 0);
    assert_eq!(done["backup_voice"]["last"]["reason"], "operator");
    assert_eq!(done["dialogue_memory"]["turns"], 0);
    assert_eq!(
        done["scene"]["renderer_pid"],
        before["scene"]["renderer_pid"]
    );
    assert_eq!(done["recording"]["run"], before["recording"]["run"]);
    let at = done["cue"]["start_sample_48k"].as_u64().unwrap() as usize;
    thread::sleep(Duration::from_millis(320));
    stop(&mut p);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let out = Command::new(path("FFMPEG_BIN").join("ffmpeg.exe"))
        .args(["-v", "error", "-nostdin", "-xerror", "-i"])
        .arg(&files[0])
        .args(["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le", "-"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let samples = out.stdout.as_chunks::<2>().0;
    let peak = |from, to| {
        samples[from..to]
            .iter()
            .map(|s| i16::from_le_bytes(*s).unsigned_abs())
            .max()
            .unwrap()
    };
    let peaks = [
        peak(0, at - 4800),
        peak(at + 4800, at + 72000),
        peak(at + 84000, samples.len()),
    ];
    assert!(
        peaks[0] <= 2 && peaks[1] > 1000 && peaks[2] <= 2,
        "{peaks:?}"
    );
    eprintln!(
        "Backup studio evidence {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"pointer":true,"samples":76800,"at":at,"peaks":peaks,
        "same_recording":true,"same_renderer":true,"approval_required":true,"memory_turns":0})
    );
}
