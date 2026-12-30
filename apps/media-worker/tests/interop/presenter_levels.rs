//! Measure independently decoded pictures while the same presenter remains
//! active on the other canvas. Keep the credit region outside the actor.
use super::*;

fn inspect(
    file: &Path,
    portrait: bool,
    with_credit: bool,
    origin: u64,
    times: [u64; 3],
    moving: bool,
    linked: bool,
) -> Value {
    let (video, raw) = raw_video(file);
    // At 540p the name plate is only a few rows high in the scaled
    // comparison picture. Check its glyphs at native resolution.
    let credit = with_credit.then(|| {
        let stripe = if portrait {
            "crop=540:96:0:844"
        } else {
            "crop=960:54:0:476"
        };
        let data = decode(
            file,
            &[
                "-an",
                "-vf",
                stripe,
                "-fps_mode",
                "passthrough",
                "-pix_fmt",
                "gray",
                "-f",
                "rawvideo",
            ],
        );
        assert_eq!(data.len(), video.len() * 51840);
        data
    });
    let mut checked = [0; 4];
    let mut credits = 0;
    let mut minimum = usize::MAX;
    let mut maximum = 0;
    let mut last = None;
    for (index, (packet, frame)) in video.iter().zip(raw.as_chunks::<48000>().0).enumerate() {
        let at = (((seconds(packet) * 1000. + origin as f64) / 40.).round() as u64) * 1920;
        if let Some(prev) = last {
            assert_eq!(at, prev + 1920);
        }
        last = Some(at);
        let phase = times.partition_point(|t| *t <= at);
        if phase == 0 && at < 9600 {
            continue;
        }
        if phase > 0 && at < times[phase - 1] + 9600 {
            continue;
        }
        checked[phase] += 1;
        let mut halves = [0_usize; 2];
        for (i, pixel) in frame[20 * 480..78 * 480]
            .as_chunks::<3>()
            .0
            .iter()
            .enumerate()
        {
            if pixel
                .iter()
                .zip(BLUE)
                .map(|(&a, b)| u32::from(a.abs_diff(b)))
                .sum::<u32>()
                > 75
            {
                halves[(i % 160) / 80] += 1;
            }
        }
        let count = halves[0] + halves[1];
        if linked && phase == if portrait { 2 } else { 1 } {
            assert_eq!(count, 0, "presenter still visible at {at}");
        } else if moving && (phase == 1 || phase == 2) {
            let expected = usize::from((phase == 1) == portrait);
            assert!(
                halves[expected] > 80 && halves[1 - expected] == 0,
                "wrong side at {at}, portrait={portrait}, phase={phase}, counts={halves:?}"
            );
            minimum = minimum.min(halves[expected]);
            maximum = maximum.max(halves[1 - expected]);
        } else if !moving && phase == if portrait { 2 } else { 1 } {
            maximum = maximum.max(count);
            assert_eq!(
                count, 0,
                "unexpected foreground at {at}, portrait={portrait}"
            );
        } else {
            minimum = minimum.min(count);
            assert!(
                count > 80,
                "missing foreground at {at}, portrait={portrait}, count={count}"
            );
        }
        if let Some(strip) = &credit
            && (moving || phase == if portrait { 2 } else { 1 })
        {
            let bright = strip[index * 51840..(index + 1) * 51840]
                .iter()
                .filter(|&&v| v > 150)
                .count();
            assert!(bright > 20, "missing credit at {at}, {bright} pixels");
            credits += 1;
        }
    }
    assert!(checked.iter().all(|n| *n >= 4), "{checked:?}");
    if moving {
        return json!({"portrait":portrait,"frames":video.len(),"checked":checked,
            "visible_min_pixels":minimum,"wrong_half_max_pixels":maximum,"credit_frames":credits});
    }
    json!({"portrait":portrait,"frames":video.len(),"checked":checked,"visible_min_pixels":minimum,"hidden_max_pixels":maximum,"hidden_credit_frames":credits})
}

#[test]
#[ignore = "packaged media and avatar workers, local receiver and clean recording"]
fn hides_one_presenter_view_while_the_other_keeps_running() {
    exercise(false, false);
}

#[test]
#[ignore = "packaged media and avatar workers, local receiver and clean recording"]
fn moves_presenter_between_sides_on_both_canvases_without_a_restart() {
    exercise(true, false);
}

#[test]
#[ignore = "packaged media and avatar workers, local RTMP receiver and clean recording"]
fn linked_placement_moves_and_crossfades_presenter_views() {
    exercise(true, true);
}

fn move_actor(addr: &str, revision: u64, fade: Option<Value>) -> u64 {
    let changes = [Canvas::Landscape, Canvas::Portrait].map(|canvas| {
        let right = (revision == 0) == (canvas == Canvas::Portrait);
        let goal = if revision == 2 {
            json!({"mode":"authored"})
        } else {
            json!({"mode":"fixed","bounds":{"x":if right{560}else{0},"y":200,"w":440,"h":560}})
        };
        json!({"layer":1,"canvas":canvas,"goal":goal})
    });
    let mut cmd = json!({"command":"place_layers","session_id":ID,"edit":{
        "version":0,"gate":0,"revision":revision,"mix_revision":0,"duration_ms":200,"changes":changes
    }});
    let linked = fade.is_some();
    if let Some(change) = fade {
        cmd["edit"]["levels"] = json!([change]);
        cmd["edit"]["mix_revision"] = revision.into();
    }
    let ack = admin(addr, cmd);
    assert_eq!(ack["placement_revision"], revision + 1, "{ack}");
    let s = wait(addr, |s| {
        s["scene"]["placement"]["last"]["revision"] == revision + 1
    });
    let event = &s["scene"]["placement"]["last"];
    assert_eq!(event["applied"], true);
    if linked {
        assert_eq!(
            s["scene"]["layer_mix"]["last"]["sample_48k"],
            event["sample_48k"]
        );
    }
    event["sample_48k"].as_u64().unwrap()
}

fn exercise(moving: bool, linked: bool) {
    for name in ["orange-duck", "studio-fox", "seed-san"] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let asset = orange_avatar::Asset::Builtin { id: name.into() };
        let mut scene = Scene::new(1, "Host".into());
        scene.background = BLUE;
        scene
            .add(Input::Avatar {
                digest: asset.content_digest().unwrap().into(),
            })
            .unwrap();
        scene.layers[0].landscape.bounds = Rect {
            x: 200,
            y: 200,
            w: 600,
            h: 560,
        };
        scene.layers[0].portrait = scene.layers[0].landscape;
        let url = format!(
            "rtmp://{}/live",
            TcpListener::bind("127.0.0.1:0")
                .unwrap()
                .local_addr()
                .unwrap()
        );
        let mut sink = receiver(&format!("{url}/test"), root, "public");
        let (mut child, addr) = start_local(
            &worker(),
            root,
            json!([{"id":"public","server":url,"stream_key":"test","canvas":"portrait"}]),
            json!({"scene":scene,"video":Profile{resolution:Resolution::P540,rate:Rate::Fps25,..Default::default()},
                "session":{"id":ID,"room_id":1,"revision":1,"title":"Presenter","actor_key":name},
                "recording":{"directory":root,"canvas":"landscape","clean":true,"container":"mp4","segment_seconds":60},
                "scene_host":{"asset":asset,"name":name}}),
            true,
        );
        let before = wait(&addr, |s| {
            s["scene"]["renderer_pid"].is_number()
                && s["scene"]["host_sample_48k"].is_number()
                && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 600
                && s["destinations"][0]["state"] == "sending"
        });
        let origin = before["destinations"][0]["source_origin_ms"]
            .as_u64()
            .unwrap();
        let mut sample = before["scene"]["host_sample_48k"].as_u64().unwrap();
        let mut times = [0; 3];
        for (i, change) in [
            json!({"layer":1,"landscape":0}),
            json!({"layer":1,"landscape":100,"portrait":0}),
            json!({"layer":1,"portrait":100}),
        ]
        .into_iter()
        .enumerate()
        {
            times[i] = if moving {
                move_actor(&addr, i as u64, linked.then_some(change))
            } else {
                send(&addr, i as u64, 200, json!([change])).sample_48k
            };
            let state = wait(&addr, |s| {
                s["scene"]["host_sample_48k"]
                    .as_u64()
                    .is_some_and(|n| n >= times[i] + 24000)
            });
            assert_eq!(
                state["scene"]["renderer_pid"],
                before["scene"]["renderer_pid"]
            );
            assert_eq!(
                state["destinations"][0]["connection"],
                before["destinations"][0]["connection"]
            );
            let next = state["scene"]["host_sample_48k"].as_u64().unwrap();
            assert!(next > sample);
            sample = next;
        }
        assert_eq!(
            admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
            true
        );
        wait_exit(&mut child);
        wait_exit(&mut sink);
        let record =
            orange_sessions::record(&root.join(crate::WORKER_PROFILE).join("SceneStudio"), 1, ID)
                .unwrap();
        assert!(record.recordings[0].complete && record.recording_runs[0].clean);
        let public = inspect(
            &root.join("public.flv"),
            true,
            name == "seed-san",
            origin,
            times,
            moving,
            linked,
        );
        let recording = inspect(
            Path::new(&record.recordings[0].path),
            false,
            name == "seed-san",
            0,
            times,
            moving,
            linked,
        );
        eprintln!(
            "{} {}",
            if linked {
                "Linked actor evidence"
            } else if moving {
                "Placement actor evidence"
            } else {
                "Layer presenter evidence"
            },
            json!({"asset":name,"same_renderer":true,"host_clock_advanced":true,"same_connection":true,"samples_48k":times,"public":public,"recording":recording})
        );
    }
}
