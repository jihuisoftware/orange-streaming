//! Reuse two layouts of one local MP4 while a single copy is on air. The
//! omitted donor owns the source mask. Measure the programme at the receivers.
use super::*;
mod balance;
mod parallel;
mod picture;
mod replace;
mod shadows;
use crate::relay::scenes::PlacementDesk;
use orange_program::scene::{Input, Rect, Scene, media::Clip};
use std::path::Path;

fn verify_effect(
    scene: Scene,
    mut panel: Panel,
    dir: std::path::PathBuf,
    rate: Rate,
    measure: impl Fn(&Path, Rate, u64, bool, bool) -> Value,
) -> Value {
    let root = background::root();
    let store = ImageStore::new(&root);
    let bundle = dir.join("effect.orange-scene");
    store.export_scene(&scene, &bundle).unwrap();
    let mut deck = Deck::default();
    deck.scenes[0] = store.import_scene(&bundle).unwrap();
    assert_eq!(scene, deck.scenes[0]);
    let mut desk = PlacementDesk::with_deck(&root, deck);
    let deadline = Instant::now() + Duration::from_secs(10);
    while desk.editor.ready().is_none() {
        assert!(
            Instant::now() < deadline,
            "waiting for the imported image preview"
        );
        desk.draw(vec![]);
        thread::sleep(Duration::from_millis(15));
    }
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = ports
        .each_ref()
        .map(|p| p.local_addr().unwrap().to_string());
    drop(ports);
    panel.destinations = vec![
        destination(&a, Canvas::Landscape),
        destination(&b, Canvas::Portrait),
    ];
    panel.profile.rate = rate;
    panel.open = true;
    let recording = panel.recording.as_mut().unwrap();
    recording.clean = true;
    recording.canvas = Some(Canvas::Landscape);
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    begin(&mut panel, &desk.editor);
    let state = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 5100
            && s["destinations"]
                .as_array()
                .is_some_and(|ds| ds.len() == 2 && ds.iter().all(|d| d["state"] == "sending"))
    });
    assert_eq!(state["recording"]["clean"], true);
    for d in state["destinations"].as_array().unwrap() {
        assert_eq!(d["quality"]["retries"], 0);
        assert_eq!(d["quality"]["skipped_frames"], 0);
    }
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let origin = |i: usize| {
        state["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    };
    let measurements = [
        measure(&dir.join("wide.flv"), rate, origin(0), false, false),
        measure(&dir.join("tall.flv"), rate, origin(1), true, false),
        measure(&files[0], rate, 0, false, true),
    ];
    json!({"fps":rate.fps(),"outputs":measurements,"skips":0,"retries":0,"package_roundtrip":true})
}

const COVER: Rect = Rect {
    x: 400,
    y: 350,
    w: 200,
    h: 300,
};

fn prepare_deck(dir: &Path, store: &ImageStore) -> (Deck, Deck) {
    let inputs = dir.join("inputs");
    fs::create_dir(&inputs).unwrap();
    let file = inputs.join("bands.mp4");
    let status=Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}",std::env::consts::EXE_SUFFIX)))
        .args(["-v","error","-nostdin","-f","lavfi","-i",
            "color=c=0x16bb34:s=640x360:r=30,drawbox=x=320:y=0:w=320:h=360:color=0x193bdb:t=fill,drawbox=x=280:y=144:w=80:h=72:color=red:t=fill",
            "-f","lavfi","-i","sine=frequency=721:sample_rate=48000:duration=12","-t","12",
            "-c:v","libx264","-pix_fmt","yuv420p","-preset","ultrafast","-g","30","-c:a","aac","-n"])
        .arg(&file).status().unwrap();
    assert!(status.success());
    let mut clip = Clip::new(store.import_clip(&file).unwrap());
    clip.stretch = true;
    clip.repeat = true;
    let mut source = Scene::new(1, "Master".into());
    source.add(Input::Media { clip: clip.clone() }).unwrap();
    source.layers[0].masks.push(COVER);
    let mut first = Deck::default();
    first.scenes[0] = source.clone();
    source.layers[0].landscape.visible = false;
    source.layers[0].portrait.visible = false;
    for offset in [0, 500] {
        source.add(Input::Media { clip: clip.clone() }).unwrap();
        let layer = source.layers.last_mut().unwrap();
        layer.landscape.bounds = Rect {
            x: offset,
            w: 500,
            ..Rect::FULL
        };
        layer.portrait.bounds = Rect {
            y: offset,
            h: 500,
            ..Rect::FULL
        };
        layer.landscape.effects.mirror = offset != 0;
        layer.portrait.effects.mirror = offset != 0;
    }
    source
        .add(Input::Solid {
            rgb: [225, 216, 28],
        })
        .unwrap();
    let label = source.layers.last_mut().unwrap();
    label.locked = true;
    label.overlay = true;
    label.landscape.bounds = Rect {
        y: 50,
        h: 80,
        ..Rect::FULL
    };
    label.portrait.bounds = label.landscape.bounds;
    let mut target = Scene::new(2, "Split".into());
    target.add(Input::Solid { rgb: [18, 20, 35] }).unwrap();
    let mut deck = Deck::default();
    deck.scenes[0] = source;
    deck.scenes[1] = target;
    deck.selected = 2;
    (first, deck)
}

fn audio(file: &Path, boundary: usize, silent: bool) -> [u64; 2] {
    let out =
        Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
            .args(["-v", "error", "-nostdin", "-xerror", "-i"])
            .arg(file)
            .args(["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le", "-"])
            .output()
            .unwrap();
    assert!(out.status.success());
    let data = out.stdout.as_chunks::<2>().0;
    let rms = |s: &[[u8; 2]]| {
        let sum = s
            .iter()
            .map(|v| f64::from(i16::from_le_bytes(*v)).powi(2))
            .sum::<f64>();
        (sum / s.len() as f64).sqrt().round() as u64
    };
    let before = rms(&data[boundary - 38400..boundary - 9600]);
    let after = rms(&data[boundary + 9600..boundary + 38400]);
    assert!(before > 800);
    if silent {
        assert!(after < 12, "unexpected audio {after}");
    } else {
        assert!(
            before.abs_diff(after) * 100 <= before * 5,
            "level changed {before} to {after}"
        );
    }
    [before, after]
}

fn check(
    file: &Path,
    rate: Rate,
    origin: u64,
    cut: u64,
    canvas: Canvas,
    clean: bool,
    silent: bool,
) -> Value {
    let tall = canvas == Canvas::Portrait;
    let placement::Frames {
        size: [w, h],
        counts,
        gaps,
        rgb,
    } = placement::decode(file, rate, tall);
    let mut red = 0;
    let mut yellow = 0;
    let mut split = 0;
    let mut single = 0;
    for (i, frame) in rgb.chunks_exact(w * h * 3).enumerate() {
        let pixels = frame.as_chunks::<3>().0;
        let at = |x: usize, y: usize| pixels[(y * h / 100) * w + x * w / 100];
        red += pixels
            .iter()
            .filter(|p| p[0] > 163 && p[1] < 88 && p[2] < 88)
            .count();
        let block = |x, y| at(x, y).iter().all(|&v| v < 24);
        let green = |x, y| at(x, y)[1] > 140 && at(x, y)[0] < 82;
        let blue = |x, y| at(x, y)[2] > 150 && at(x, y)[1] < 108;
        let next = origin + i as u64 * (rate.samples() as u64) >= cut;
        let stripe = at(20, 9);
        let label = stripe[0] > 150 && stripe[1] > 150 && stripe[2] < 80;
        assert_eq!(label, next && !clean, "overlay at {i} {stripe:?}");
        yellow += usize::from(label);
        if next {
            let good = if tall {
                green(20, 25)
                    && block(50, 25)
                    && blue(80, 25)
                    && blue(20, 75)
                    && block(50, 75)
                    && green(80, 75)
            } else {
                green(10, 50)
                    && block(25, 50)
                    && blue(40, 50)
                    && blue(60, 50)
                    && block(75, 50)
                    && green(90, 50)
            };
            assert!(good, "split at {i} on {canvas:?}");
            split += 1;
        } else {
            assert!(
                green(20, 50) && block(50, 50) && blue(80, 50),
                "single at {i} on {canvas:?}"
            );
            single += 1;
        }
    }
    assert_eq!(red, 0, "source mask was lost");
    assert!(single > 20 && split > 20);
    let levels = audio(file, (cut - origin) as usize, silent);
    json!({"canvas":canvas,"clean":clean,"origin_48k":origin,"size":[w,h],"frames":counts[0],
        "aac_packets":counts[1],"max_pts_error_us":gaps,"before":single,"after":split,
        "red_pixels":red,"overlay_frames":yellow,"rms":levels})
}

fn run(rate: Rate, silent: bool) -> Value {
    let (dir, _, mut panel) = prepare(&format!("reuse-layers-{}", rate.fps()));
    let root = background::root();
    let store = ImageStore::new(&root);
    let (first, deck) = prepare_deck(&dir, &store);
    let mut active = PlacementDesk::with_deck(&root, first);
    active.await_crop_source();
    let mut desk = PlacementDesk::with_deck(&root, deck.clone());
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = ports
        .each_ref()
        .map(|s| s.local_addr().unwrap().to_string());
    drop(ports);
    panel.destinations = vec![
        destination(&a, Canvas::Landscape),
        destination(&b, Canvas::Portrait),
    ];
    panel.profile.rate = rate;
    panel.open = true;
    panel.recording.as_mut().unwrap().clean = true;
    let record = if silent {
        Canvas::Portrait
    } else {
        Canvas::Landscape
    };
    panel.recording.as_mut().unwrap().canvas = Some(record);
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    begin(&mut panel, &active.editor);
    drop(active);
    let first = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1300
            && s["destinations"]
                .as_array()
                .is_some_and(|d| d.len() == 2 && d.iter().all(|o| o["state"] == "sending"))
    });
    assert_eq!(first["recording"]["clean"], true);
    for label in [
        "复用图层",
        "Split · #2",
        "Master · #1",
        "色块 #4",
        "视频 #3",
        "视频 #2",
    ] {
        desk.click(label);
    }
    if silent {
        desk.click("新增素材关闭推流、录像和监听声音");
    }
    assert!(desk.saves.is_empty() && desk.editor.pending() && desk.editor.ready().is_none());
    press(&mut panel, &mut desk.editor, egui::Key::F9, true);
    thread::sleep(Duration::from_millis(380));
    assert_eq!(
        panel.active.as_ref().unwrap().state().snapshot["scene"]["version"],
        0
    );
    desk.click("加入当前草稿");
    assert_eq!(desk.saves.len(), 1);
    assert_eq!(deck.scenes[0], desk.saves[0].scenes[0]);
    let until = Instant::now() + Duration::from_secs(15);
    while desk.editor.ready().is_none() {
        desk.draw(vec![]);
        assert!(Instant::now() < until, "copy did not load");
        thread::sleep(Duration::from_millis(25));
    }
    let ready = desk.editor.ready().unwrap();
    assert_eq!(ready.layers.len(), 4);
    assert_eq!(ready.media_files().len(), 1);
    for layer in &ready.layers[1..3] {
        assert_eq!(ready.masks_for(layer), [COVER]);
    }
    assert!(ready.layers[3].locked && ready.layers[3].overlay);
    let package = dir.join("split.orange-scene");
    store.export_scene(ready, &package).unwrap();
    assert_eq!(
        ImageStore::new(&dir.join("transferred"))
            .import_scene(&package)
            .unwrap(),
        *ready
    );
    preload::click(&mut panel, &mut desk.editor, "预载预览素材");
    assert_eq!(
        preload::ready(panel.active.as_ref().unwrap())["scene"]["version"],
        0
    );
    press(&mut panel, &mut desk.editor, egui::Key::F9, true);
    let cut = wait(panel.active.as_ref().unwrap(), |s| {
        s["scene"]["id"] == 2 && s["scene"]["pending"] == false
    });
    assert_eq!(cut["scene"]["version"], 1);
    let at = cut["scene"]["sample_48k"].as_u64().unwrap();
    thread::sleep(Duration::from_millis(1350));
    let done = panel.active.as_ref().unwrap().state().snapshot;
    assert_eq!(done["recording"]["state"], "recording");
    for i in 0..2 {
        assert_eq!(
            first["destinations"][i]["connection"],
            done["destinations"][i]["connection"]
        );
        assert_eq!(done["destinations"][i]["quality"]["retries"], 0);
    }
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let origin = |i: usize| {
        first["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    };
    let outputs = [
        check(
            &dir.join("wide.flv"),
            rate,
            origin(0),
            at,
            Canvas::Landscape,
            false,
            silent,
        ),
        check(
            &dir.join("tall.flv"),
            rate,
            origin(1),
            at,
            Canvas::Portrait,
            false,
            silent,
        ),
        check(&files[0], rate, 0, at, record, true, silent),
    ];
    json!({"fps":rate.fps(),"silent":silent,"cut_48k":at,"saved_edits":desk.saves.len(),
        "same_connections":true,"early_take_blocked":true,"round_trip":true,"source_unchanged":true,
        "clips":2,"distinct_media":1,"outputs":outputs})
}

#[test]
#[ignore = "packaged workers, isolated test profile, two local receivers and FFmpeg"]
fn layer_reuse_keeps_masks_and_audio_when_a_source_appears_twice() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        eprintln!("Layer reuse evidence {}", run(rate, rate == Rate::Fps30));
    }
}
