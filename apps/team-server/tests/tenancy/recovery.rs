//! Local RTMP listeners record the streams for packet/audio checks and
//! independently timestamp the first decoded RGB frame while still live.
use super::*;
use std::io::Read;
use tokio::sync::oneshot;

type Frame = oneshot::Receiver<(Instant, [u8; 768])>;

pub(super) fn listeners(
    tools: &Path,
    dir: &Path,
    servers: &[String],
    prefix: &str,
) -> (Vec<Service>, Vec<Frame>) {
    servers
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let log = std::fs::File::create(dir.join(format!("{prefix}-{i}.log"))).unwrap();
            let mut child = Command::new(tools.join("ffmpeg"))
                .args([
                    "-nostdin",
                    "-v",
                    "warning",
                    "-listen",
                    "1",
                    "-analyzeduration",
                    "250000",
                    "-probesize",
                    "1000000",
                    "-threads",
                    "1",
                    "-i",
                    &format!("{s}/schedule-test"),
                    "-map",
                    "0:v:0",
                    "-map",
                    "0:a:0",
                    "-c",
                    "copy",
                    "-flush_packets",
                    "1",
                    "-f",
                    "flv",
                ])
                .arg(dir.join(format!("{prefix}-{i}.flv")))
                .args([
                    "-map",
                    "0:v:0",
                    "-an",
                    "-vf",
                    "scale=16:16:flags=area",
                    "-pix_fmt",
                    "rgb24",
                    "-c:v",
                    "rawvideo",
                    "-threads",
                    "1",
                    "-fps_mode",
                    "passthrough",
                    "-flush_packets",
                    "1",
                    "-f",
                    "rawvideo",
                    "pipe:1",
                ])
                .stdout(Stdio::piped())
                .stderr(log)
                .spawn()
                .unwrap();
            let mut stream = child.stdout.take().unwrap();
            let (send, reading) = oneshot::channel();
            std::thread::spawn(move || {
                let mut rgb = [0; 768];
                if stream.read_exact(&mut rgb).is_ok() {
                    let _ = send.send((Instant::now(), rgb));
                    let _ = std::io::copy(&mut stream, &mut std::io::sink());
                }
            });
            (Service(child), reading)
        })
        .unzip()
}

pub(super) async fn decoded(start: Instant, frames: Vec<Frame>) -> Value {
    assert_eq!(frames.len(), 2);
    let mut elapsed = vec![];
    for rx in frames {
        let (at, rgb) = tokio::time::timeout(Duration::from_secs(12), rx)
            .await
            .expect("no decoded frame")
            .expect("RTMP receiver exited");
        let ms = at.duration_since(start).as_millis();
        assert!(ms > 0 && ms < 90000);
        for &[r, g, b] in rgb.as_chunks::<3>().0 {
            assert!(
                g > 135 && r < 85 && b < 110,
                "first decoded frame was not the protective scene: {r} {g} {b}"
            );
        }
        elapsed.push(ms);
    }
    json!(elapsed)
}

pub(super) async fn recognize(
    c: &Client,
    url: &str,
    token: &str,
    id: &Value,
    generation: i32,
    origin: &str,
) -> Value {
    let until = Instant::now() + Duration::from_secs(10);
    let targets = loop {
        let desk = ok(c, url, token, json!({"operation":"console","id":id})).await;
        assert_eq!(desk["generation"], generation);
        assert_eq!(desk["recovery"]["origin"], origin);
        let lanes = desk["recovery"]["targets"].as_array().unwrap();
        assert_eq!(lanes.len(), 2);
        // AAC packets carry silence on the protective scene. Check the
        // worker clocks independently of the decoded audio observation.
        if lanes
            .iter()
            .all(|t| t["offer"]["connection"].is_i64() && t["offer"]["audio_recent"] == true)
        {
            break lanes.clone();
        }
        assert!(Instant::now() < until, "recovery unavailable: {lanes:?}");
        sleep(Duration::from_millis(140)).await;
    };
    let mut ms = vec![];
    for (i, t) in targets.iter().enumerate() {
        assert_eq!(t["destination"], format!("out{i}"));
        assert_eq!(t["canvas"], if i == 0 { "landscape" } else { "portrait" });
        assert_eq!(t["loopback"], true);
        assert_eq!(t["video_reported"], true);
        assert!(t["controlled"].is_null() && t["platform"].is_null());
        let expected = &t["offer"]["expected"];
        assert_eq!(expected["picture"], "backup");
        let nonce = |n: usize| format!("{:032x}", generation as usize * 10000 + i * 100 + n);
        let mut request = json!({"operation":"viewer_check","generation":generation,"id":id,
            "check":{"request_id":nonce(1),"destination":t["destination"],"connection":t["offer"]["connection"],
            "receiver":"controlled_receiver","picture":true,"sound":false}});
        let ordinary = ok(c, url, token, request.clone()).await;
        assert!(ordinary["recovery"]["targets"][i]["controlled"].is_null());
        request["recognition"] = expected.clone();
        assert_eq!(
            call(c, url, token, request.clone()).await.0,
            StatusCode::CONFLICT
        );
        request["check"]["request_id"] = json!(nonce(2));
        for (path, value) in [
            ("/recognition/picture", json!("primary")),
            ("/recognition/revision", json!(981)),
            ("/check/connection", json!(9981201)),
            ("/check/receiver", json!("platform_player")),
            ("/generation", json!(generation + 1)),
            ("/check/picture", json!(false)),
        ] {
            let mut invalid = request.clone();
            *invalid.pointer_mut(path).unwrap() = value;
            let code = call(c, url, token, invalid).await.0;
            assert_eq!(
                code,
                if path == "/check/picture" {
                    StatusCode::UNPROCESSABLE_ENTITY
                } else {
                    StatusCode::CONFLICT
                },
                "{path}"
            );
        }
        let first = ok(c, url, token, request.clone()).await;
        let proof = &first["recovery"]["targets"][i]["controlled"];
        assert_eq!(proof["recognized"], *expected);
        assert_eq!(proof["sound"], false);
        assert_eq!(proof["connection"], t["offer"]["connection"]);
        let delay = proof["elapsed_ms"].as_i64().unwrap();
        let sent = t["first_video_report_ms"].as_i64().unwrap();
        assert!(delay >= sent && sent >= 0);
        ms.push(json!({"video_report_ms":sent,"confirmed_ms":delay,
            "audio_recent":t["offer"]["audio_recent"],"heard_sound":proof["sound"]}));
        if i == 0 {
            assert!(first["recovery"]["targets"][1]["controlled"].is_null())
        }
        for key in [2, 3] {
            request["check"]["request_id"] = json!(nonce(key));
            let replay = ok(c, url, token, request.clone()).await;
            assert_eq!(replay["recovery"]["targets"][i]["controlled"], *proof);
        }
    }
    json!(ms)
}

pub(super) fn archived(run: &Value, origin: &str, marks: &Value) {
    assert_eq!(run["recovery"]["origin"], origin);
    let lanes = run["recovery"]["targets"].as_array().unwrap();
    assert_eq!(lanes.len(), 2);
    for (i, t) in lanes.iter().enumerate() {
        assert!(t["offer"].is_null() && t["platform"].is_null());
        assert_eq!(t["controlled"]["recognized"]["picture"], "backup");
        assert_eq!(t["controlled"]["elapsed_ms"], marks[i]["confirmed_ms"]);
        assert_eq!(t["first_video_report_ms"], marks[i]["video_report_ms"]);
    }
}
