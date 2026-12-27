//! Measure independently decoded pictures while the same presenter remains
//! active on the other canvas. Keep the credit region outside the actor.
use super::*;

fn inspect(file: &Path, portrait: bool, with_credit: bool, origin: u64, times: [u64; 3]) -> Value {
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
        let count = frame[20 * 480..78 * 480]
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|p| {
                p.iter()
                    .zip(BLUE)
                    .map(|(&a, b)| u32::from(a.abs_diff(b)))
                    .sum::<u32>()
                    > 75
            })
            .count();
        if phase == if portrait { 2 } else { 1 } {
            maximum = maximum.max(count);
            assert_eq!(
                count, 0,
                "unexpected foreground at {at}, portrait={portrait}"
            );
            if let Some(strip) = &credit {
                let bright = strip[index * 51840..(index + 1) * 51840]
                    .iter()
                    .filter(|&&v| v > 150)
                    .count();
                assert!(bright > 20, "missing credit at {at}, {bright} pixels");
                credits += 1;
            }
        } else {
            minimum = minimum.min(count);
            assert!(
                count > 80,
                "missing foreground at {at}, portrait={portrait}, count={count}"
            );
        }
    }
    assert!(checked.iter().all(|n| *n >= 4), "{checked:?}");
    json!({"portrait":portrait,"frames":video.len(),"checked":checked,"visible_min_pixels":minimum,"hidden_max_pixels":maximum,"hidden_credit_frames":credits})
}

#[test]
#[ignore = "packaged media and avatar workers, local receiver and clean recording"]
fn hides_one_presenter_view_while_the_other_keeps_running() {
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
            let event = send(&addr, i as u64, 200, json!([change]));
            times[i] = event.sample_48k;
            let state = wait(&addr, |s| {
                s["scene"]["host_sample_48k"]
                    .as_u64()
                    .is_some_and(|n| n >= event.sample_48k + 24000)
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
        );
        let recording = inspect(
            Path::new(&record.recordings[0].path),
            false,
            name == "seed-san",
            0,
            times,
        );
        eprintln!(
            "Layer presenter evidence {}",
            json!({"asset":name,"same_renderer":true,"host_clock_advanced":true,"same_connection":true,"samples_48k":times,"public":public,"recording":recording})
        );
    }
}
