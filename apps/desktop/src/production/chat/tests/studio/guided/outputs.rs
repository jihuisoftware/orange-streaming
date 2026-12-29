use super::*;
use crate::production::worker::Attachment;
use orange_program::materials::{Catalog, guided::Binding};

struct Cleanup(std::path::PathBuf);
impl Drop for Cleanup {
    fn drop(&mut self) {
        if let Ok(Some(link)) = Attachment::discover(self.0.clone(), 1)
            && let Ok(run) = link.attach(Default::default())
        {
            run.stop();
        }
    }
}

#[test]
#[ignore = "local Mandarin speech, two FFmpeg listeners and an isolated background handoff"]
fn guided_review_rejoins_the_frozen_catalogue_and_both_receivers() {
    let home = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let _cleanup = Cleanup(home.clone());
    let (dir, mut editor, mut panel, asset) = setup_offline("guided-background");
    let mut wide = add_target(
        &dir,
        &mut panel,
        Platform::Custom,
        Canvas::Landscape,
        "wide",
    );
    let mut tall = add_target(&dir, &mut panel, Platform::Custom, Canvas::Portrait, "tall");
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let initial = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 900
            && s["destinations"]
                .as_array()
                .is_some_and(|d| d.len() == 2 && d.iter().all(|v| v["state"] == "sending"))
    });
    let session = initial["session_id"].as_str().unwrap().to_owned();
    take_scene(run, &initial, &asset);
    let ready = wait(run, |s| {
        s["scene"]["host_present"] == true && s["scene"]["pending"] == false
    });
    let catalogue = Catalog {
        cards: panel.host.studio_materials().to_vec(),
    }
    .published();
    let guide = Binding {
        scene: ready["scene"]["version"].as_u64().unwrap(),
        renderer: ready["scene"]["renderer_pid"].as_u64().unwrap() as u32,
        host: ready["handoff"]["revision"].as_u64().unwrap(),
        standby: ready["standby"]["revision"].as_u64().unwrap(),
        prior: ready["cue"]["generation"].as_u64().unwrap_or(0),
        sources: catalogue.pick(&[0]).unwrap(),
    };
    let request = json!({"command":"material_question","host_revision":guide.host,
        "request_id":nonce().unwrap(),"guide":guide,"draft":{"method":"manual"}});
    for field in ["scene", "renderer", "host", "standby", "prior"] {
        let mut bad = request.clone();
        bad["guide"][field] = (bad["guide"][field].as_u64().unwrap() + 1).into();
        assert!(run.fixture_command(bad).is_err(), "{field}");
    }
    let mut changed = catalogue;
    changed.cards[0].facts.push_str("private-alteration");
    let mut bad = request.clone();
    bad["guide"]["sources"] = json!(changed.pick(&[0]).unwrap());
    assert!(run.fixture_command(bad).is_err());
    let accepted = run.fixture_command(request.clone()).unwrap();
    assert_eq!(accepted, run.fixture_command(request).unwrap());
    let draft = wait(run, |s| s["cue"]["state"] == "awaiting_review");
    assert_eq!(draft["cue"]["generation"], accepted["generation"]);
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    panel.keep_running(&ctx).unwrap();
    let until = Instant::now() + Duration::from_secs(8);
    loop {
        let (pending, done, note) = panel.background_exit();
        if done {
            break;
        }
        assert!(pending && Instant::now() < until, "{note:?}");
        thread::sleep(Duration::from_millis(30));
    }
    panel.active.take();
    drop(panel);
    let mut panel = Panel::new(&mut editor).unwrap();
    panel.exe = path("ORANGE_TEST_MEDIA_WORKER");
    panel.host_profile(&dir);
    let link = Attachment::discover(home.clone(), 1).unwrap().unwrap();
    panel.attach(link, ctx.clone(), &mut editor).unwrap();
    let restored = wait(panel.active.as_ref().unwrap(), |s| {
        s["cue"]["state"] == "awaiting_review"
    });
    assert_eq!(restored["cue"]["generation"], draft["cue"]["generation"]);
    assert_eq!(
        restored["material_qa"]["catalog"],
        panel.chat.library.broadcast_digest()
    );
    click(&ctx, &mut panel, "填入话术");
    click(&ctx, &mut panel, "批准资料答复并播报");
    let done = wait(panel.active.as_ref().unwrap(), |s| {
        s["cue"]["state"] == "finished"
    });
    assert_eq!(done["cue"]["utterance"], manual::LINE);
    assert_eq!(done["dialogue_memory"]["turns"], 0);
    for n in 0..2 {
        assert_eq!(
            done["destinations"][n]["connection"],
            initial["destinations"][n]["connection"]
        );
    }
    let at = done["cue"]["start_sample_48k"].as_u64().unwrap() as usize;
    thread::sleep(Duration::from_millis(700));
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let videos = movies(&dir);
    assert_eq!(videos.len(), 1);
    let outputs = [
        dual::output(&dir.join("wide.flv"), at, false),
        dual::output(&dir.join("tall.flv"), at, true),
        dual::output(&videos[0], at, false),
    ];
    let record = orange_sessions::record(&home, 1, &session).unwrap();
    assert_eq!(record.lost, 0);
    assert!(record.answers.is_empty() && record.outputs.len() == 2);
    assert_eq!(
        record
            .events
            .iter()
            .filter(|e| e.2 == "material_question")
            .count(),
        1
    );
    assert!(
        record
            .outputs
            .iter()
            .all(|o| o.retries == 0 && o.connections.total == 1)
    );
    eprintln!(
        "Guided handoff evidence {}",
        json!({"outputs":outputs,"approved_sample":at,
        "stale_fields_denied":5,"altered_sources_denied":true,"retry_idempotent":true,"rejoined":true,"connections_kept":true,"lost":0,"retries":0})
    );
}
