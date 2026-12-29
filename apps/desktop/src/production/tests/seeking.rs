//! Exercise the actual studio preview while the frozen programme is playing.
//! The late frames and their audio marker must stay out of both RTMP outputs.
use super::*;
use eframe::egui::{Context, Event, PointerButton, Pos2};
use orange_program::scene::{
    Input, Scene,
    media::{Clip, Trim},
    subtitles::Subtitles,
};
use orange_program::video::Rate;
use std::path::Path;

fn draw(ctx: &Context, editor: &mut Editor, events: Vec<Event>) -> egui::FullOutput {
    ctx.run(
        egui::RawInput {
            events,
            focused: true,
            screen_rect: Some(egui::Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(1420., 1550.),
            )),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                editor.edit(ui, |_| {
                    panic!("a navigation request tried to save the draft")
                });
            });
        },
    )
}

fn click(ctx: &Context, editor: &mut Editor, name: &str) {
    draw(ctx, editor, vec![]);
    let frame = draw(ctx, editor, vec![]);
    let at = frame
        .shapes
        .iter()
        .find_map(|s| {
            if let egui::Shape::Text(t) = &s.shape
                && t.galley.job.text == name
            {
                let rect = t.visual_bounding_rect().intersect(s.clip_rect);
                if rect.is_positive() {
                    return Some(rect.center());
                }
            }
            None
        })
        .unwrap_or_else(|| panic!("missing control {name}"));
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    draw(ctx, editor, vec![Event::PointerMoved(at), button(true)]);
    draw(ctx, editor, vec![button(false)]);
}

fn check_preview(ctx: &Context, editor: &mut Editor, ms: u64, channel: usize, subtitle: bool) {
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        draw(ctx, editor, vec![]);
        if let Some((at, pixels)) = editor.preview_samples(1)
            && at == ms * 48
            && editor.ready().is_some()
            && pixels[0][channel] > 190
        {
            assert_eq!(
                pixels
                    .iter()
                    .filter(|p| p[..3].iter().all(|&v| v > 170))
                    .count()
                    > 10,
                subtitle,
                "text at {ms}"
            );
            return;
        }
        assert!(
            Instant::now() < deadline,
            "target {ms}, actual {:?}",
            editor.preview_samples(1).map(|(s, p)| (s / 48, p[0]))
        );
        thread::sleep(Duration::from_millis(18));
    }
}

fn input(dir: &Path, fade: bool) -> Editor {
    let store = ImageStore::new(&background::root());
    let file = dir.join("source.mp4");
    let status=Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}",std::env::consts::EXE_SUFFIX)))
        .args(["-nostdin","-v","error","-f","lavfi","-i",
            "color=c=red:s=320x180:r=25:d=32,drawbox=x=0:y=0:w=iw:h=ih:color=lime:t=fill:enable='between(t,17,23)',drawbox=x=0:y=0:w=iw:h=ih:color=blue:t=fill:enable='gte(t,23)'",
            "-f","lavfi","-i","aevalsrc='if(lt(t,17),0.17*sin(2*PI*700*t),0.17*sin(2*PI*1700*t))':s=48000:d=32",
            "-pix_fmt","yuv420p","-c:v","libx264","-preset","ultrafast","-g","100","-c:a","aac"])
        .arg(&file).status().unwrap();
    assert!(status.success());
    let mut clip = Clip::new(store.import_clip(&file).unwrap());
    fs::remove_file(file).unwrap();
    let captions = dir.join("preview.srt");
    fs::write(
        &captions,
        "1\n00:00:19,200 --> 00:00:21,300\n绿色预览\n\n2\n00:00:26,200 --> 00:00:26,900\n蓝色预览",
    )
    .unwrap();
    let mut track = Subtitles::new(store.import_subtitles(&captions).unwrap());
    track.shift_ms = 100;
    track.landscape.size = 60;
    clip.subtitles = Some(Box::new(track));
    clip.trim = Trim {
        start_ms: 1000,
        end_ms: Some(29000),
    };
    clip.stretch = true;
    let mut deck = Deck::default();
    let mut scene = Scene::new(1, "Seek fixture".into());
    if fade {
        scene.background = [0; 3];
        clip.fades.video = orange_program::scene::media::Fade {
            in_ms: 2000,
            out_ms: 2000,
        };
    }
    scene.add(Input::Media { clip }).unwrap();
    deck.scenes[0] = scene;
    Editor::with_assets(deck, Ok(store)).independent()
}

#[test]
#[ignore = "uses disposable studio storage, native decoder and FFmpeg"]
fn preview_fade_obeys_trimmed_position_while_paused() {
    let (dir, _, _) = prepare("fade-seek");
    let ctx = Context::default();
    let mut editor = input(&dir, true);
    let saved = editor.saved_scenes();
    let until = Instant::now() + Duration::from_secs(10);
    while editor.ready().is_none() {
        draw(&ctx, &mut editor, vec![]);
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(20));
    }
    click(&ctx, &mut editor, "精确定位…");
    let mut samples = vec![];
    for (name, ms, c, expected) in [
        ("到入点", 1000u64, 0, 0u8),
        ("+1 秒", 2000, 0, 127),
        ("+1 秒", 3000, 0, 254),
        ("到末尾", 28999, 2, 0),
        ("−1 秒", 27999, 2, 127),
        ("−1 秒", 26999, 2, 254),
    ] {
        click(&ctx, &mut editor, name);
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            draw(&ctx, &mut editor, vec![]);
            if let Some((at, pixels)) = editor.preview_samples(1)
                && editor.ready().is_some()
                && at == ms * 48
            {
                let observed = pixels[0][c];
                assert!(
                    expected.abs_diff(observed) < 6,
                    "at {ms}ms {observed} vs {expected}"
                );
                samples.push((ms, observed));
                break;
            }
            assert!(Instant::now() < until, "seek {ms}");
            thread::sleep(Duration::from_millis(20));
        }
    }
    assert_eq!(saved, editor.saved_scenes());
    println!(
        "Preview fade evidence {}",
        json!({"samples":samples,"saved_unchanged":true})
    );
}

fn decoded(path: &Path, args: &[&str]) -> Vec<u8> {
    let out = Command::new(
        super::path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)),
    )
    .args(["-nostdin", "-v", "error", "-xerror", "-i"])
    .arg(path)
    .args(args)
    .arg("-")
    .output()
    .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}
fn verify(path: &Path) -> Value {
    let video = decoded(
        path,
        &[
            "-an",
            "-vf",
            "scale=8:8:flags=area",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let frames = video.as_chunks::<192>().0;
    assert!(frames.len() >= 60);
    assert!(
        frames.iter().all(|frame| frame
            .as_chunks::<3>()
            .0
            .iter()
            .all(|[r, g, b]| *r > 185 && *g < 65 && *b < 65)),
        "preview picture reached the output"
    );
    let pcm = decoded(path, &["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"]);
    let mut wanted = 0;
    let mut outside = 0f64;
    for chunk in pcm.as_chunks::<19200>().0 {
        let amplitude = |hz: f64| {
            let mut sum = (0., 0.);
            for (i, sample) in chunk.as_chunks::<2>().0.iter().enumerate() {
                let phase = std::f64::consts::TAU * i as f64 * hz / 48000.;
                let x = f64::from(i16::from_le_bytes(*sample));
                sum.0 += phase.sin() * x;
                sum.1 += phase.cos() * x;
            }
            sum.0.hypot(sum.1) / 4800.
        };
        if amplitude(700.) > 2000. {
            wanted += 1
        }
        outside = outside.max(amplitude(1700.));
    }
    assert!(
        wanted >= 9 && outside < 120.,
        "audio windows {wanted}, preview amplitude {outside}"
    );
    json!({"red_frames":frames.len(),"programme_windows":wanted,"peak_preview_frequency":outside})
}

fn loop_excerpt(ctx: &Context, editor: &mut Editor, panel: &mut Panel) -> Value {
    click(ctx, editor, "编辑播放区间…");
    click(ctx, editor, "用暂停位置设入点");
    click(ctx, editor, "精确定位…");
    click(ctx, editor, "+1 秒");
    check_preview(ctx, editor, 20300, 1, true);
    click(ctx, editor, "用暂停位置设出点");
    click(ctx, editor, "循环试播选段");
    assert!(editor.ready().is_none());
    press(panel, editor, egui::Key::F9, true);
    let until = Instant::now() + Duration::from_secs(9);
    let mut loops = 0;
    let mut last = None;
    let mut seen = 0;
    let mut caption_frames = 0;
    let mut min = u64::MAX;
    let mut max = 0;
    while loops < 2 {
        draw(ctx, editor, vec![]);
        assert!(editor.ready().is_none(), "trial became eligible for a take");
        if let Some((at, pixels)) = editor.preview_samples(1)
            && Some(at) != last
        {
            assert!(
                (19300 * 48..20300 * 48).contains(&at),
                "outside excerpt at {at}"
            );
            assert!(pixels[0][1] > 190, "unexpected picture at {at}");
            if pixels
                .iter()
                .filter(|p| p[..3].iter().all(|&v| v > 170))
                .count()
                > 10
            {
                caption_frames += 1;
            }
            if last.is_some_and(|prior| prior > at) {
                loops += 1;
            }
            min = min.min(at);
            max = max.max(at);
            last = Some(at);
            seen += 1;
        }
        assert!(Instant::now() < until, "loop count {loops} at {last:?}");
        thread::sleep(Duration::from_millis(17));
    }
    assert!(seen > 10 && caption_frames == seen && min == 19300 * 48 && max > 20100 * 48);
    click(ctx, editor, "暂停");
    draw(ctx, editor, vec![]);
    let frozen = editor.preview_samples(1).unwrap().0;
    thread::sleep(Duration::from_millis(230));
    draw(ctx, editor, vec![]);
    assert_eq!(editor.preview_samples(1).unwrap().0, frozen);
    click(ctx, editor, "返回草稿预览");
    click(ctx, editor, "取消选段");
    let until = Instant::now() + Duration::from_secs(7);
    while editor.ready().is_none() {
        draw(ctx, editor, vec![]);
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(15));
    }
    let restored = editor.preview_samples(1).unwrap().0;
    assert!((1000 * 48..4000 * 48).contains(&restored));
    json!({"loops":loops,"preview_frames":seen,"caption_frames":caption_frames,"min_48k":min,"max_48k":max,
        "held_48k":frozen,"restored_48k":restored,"f9_blocked":true})
}

#[test]
#[ignore = "requires the packaged media worker, FFmpeg and an isolated studio profile"]
fn draft_seek_and_subtitle_jumps_cannot_move_the_live_playhead() {
    run_preview(false)
}

#[test]
#[ignore = "packaged media worker, local MP4 and two isolated receivers"]
fn loop_unsaved_excerpt_without_changing_programme_or_draft() {
    run_preview(true)
}

fn run_preview(trial: bool) {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let name = if trial { "excerpt" } else { "draft-seek" };
        let (dir, _, mut panel) = prepare(&format!("{name}-{}", rate.fps()));
        let ctx = Context::default();
        let mut editor = input(&dir, false);
        let saved = editor.saved_scenes();
        let until = Instant::now() + Duration::from_secs(10);
        while editor.ready().is_none() {
            draw(&ctx, &mut editor, vec![]);
            assert!(Instant::now() < until, "preview did not open");
            thread::sleep(Duration::from_millis(20));
        }
        let leases = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
        let addrs = leases
            .each_ref()
            .map(|v| v.local_addr().unwrap().to_string());
        drop(leases);
        let mut wide = listen(&dir, &addrs[0], "wide");
        let mut tall = listen(&dir, &addrs[1], "tall");
        panel.destinations = vec![
            destination(&addrs[0], Canvas::Landscape),
            destination(&addrs[1], Canvas::Portrait),
        ];
        panel.profile.rate = rate;
        panel.open = true;
        begin(&mut panel, &editor);
        editor.live_output(true);
        let run = panel.active.as_ref().unwrap();
        let first = wait(run, |s| {
            s["destinations"]
                .as_array()
                .is_some_and(|ds| ds.len() == 2 && ds.iter().all(|d| d["state"] == "sending"))
                && s["recording"]["duration_ms"].as_u64().unwrap_or(0) >= 1200
        });
        click(&ctx, &mut editor, "精确定位…");
        click(&ctx, &mut editor, "到入点");
        check_preview(&ctx, &mut editor, 1000, 0, false);
        click(&ctx, &mut editor, "核对字幕与时间");
        for _ in 0..15 {
            draw(&ctx, &mut editor, vec![]);
        }
        click(&ctx, &mut editor, "定位到本条字幕");
        check_preview(&ctx, &mut editor, 19300, 1, true);
        let details = if trial {
            loop_excerpt(&ctx, &mut editor, &mut panel)
        } else {
            click(&ctx, &mut editor, "下一条");
            click(&ctx, &mut editor, "定位到本条字幕");
            check_preview(&ctx, &mut editor, 26300, 2, true);
            click(&ctx, &mut editor, "精确定位…");
            click(&ctx, &mut editor, "−40 ms");
            check_preview(&ctx, &mut editor, 26260, 2, false);
            click(&ctx, &mut editor, "+40 ms");
            check_preview(&ctx, &mut editor, 26300, 2, true);
            click(&ctx, &mut editor, "到末尾");
            check_preview(&ctx, &mut editor, 28999, 2, false);
            thread::sleep(Duration::from_millis(1300));
            check_preview(&ctx, &mut editor, 28999, 2, false);
            json!({"preview_positions_ms":[1000,19300,26300,26260,26300,28999],"stable_hold_ms":1300})
        };
        assert_eq!(editor.saved_scenes(), saved);
        let run = panel.active.as_ref().unwrap();
        let last = wait(run, |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) >= 3250
        });
        for s in [&first, &last] {
            assert_eq!(s["scene"]["version"], 0);
            assert_eq!(s["scene"]["media_revision"], 0);
            assert_eq!(s["scene"]["media"][0]["paused"], false);
            assert_eq!(s["scene"]["media"][0]["trim"]["start_ms"], 1000);
            assert_eq!(
                s["scene"]["media"][0]["position"],
                s["scene"]["media_sample"]
            );
            for (i, d) in s["destinations"].as_array().unwrap().iter().enumerate() {
                assert_eq!(d["state"], "sending");
                assert_eq!(d["connection"], first["destinations"][i]["connection"]);
            }
        }
        assert!(
            last["scene"]["media_sample"].as_u64().unwrap()
                > first["scene"]["media_sample"].as_u64().unwrap() + 48000
        );
        stop(&mut panel);
        finish(&mut wide);
        finish(&mut tall);
        let movies = movies(&dir);
        assert_eq!(movies.len(), 1);
        let outputs = [
            dir.join("wide.flv"),
            dir.join("tall.flv"),
            movies[0].clone(),
        ]
        .map(|p| verify(&p));
        let mut report = json!({"version":env!("CARGO_PKG_VERSION"),"fps":rate.fps(),"trim_ms":[1000,29000],
            "start_sample":first["scene"]["media_sample"],"end_sample":last["scene"]["media_sample"],
            "outputs":outputs,"same_connections":true,"unchanged_draft":true,"programme_revision":0});
        report
            .as_object_mut()
            .unwrap()
            .extend(details.as_object().unwrap().clone());
        if trial {
            eprintln!("Excerpt loop evidence {report}");
        } else {
            eprintln!("Preview seek evidence {report}");
        }
    }
}
