use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};

pub(super) fn desktop(
    url: &str,
    key: &str,
    room: i64,
    show: &Value,
    dir: &Path,
) -> Option<Service> {
    std::env::var_os("ORANGE_TEST_DESKTOP_PANEL").map(|test| {
        Service(
            Command::new(test)
                .args([
                    "native_viewer_tracks_remote_programme_through_takeover",
                    "--ignored",
                    "--nocapture",
                ])
                .env(
                    "ORANGE_TEST_TEAM_BASE",
                    url.strip_suffix("/v1/team").unwrap(),
                )
                .env("ORANGE_TEST_TEAM_MEMBER", key)
                .env("ORANGE_TEST_PREVIEW_ROOM", room.to_string())
                .env(
                    "ORANGE_TEST_PREVIEW_SHOW",
                    show.as_i64().unwrap().to_string(),
                )
                .env("ORANGE_TEST_PREVIEW_DIR", dir)
                .spawn()
                .unwrap(),
        )
    })
}
pub(super) async fn desktop_ready(dir: &Path, child: &mut Service) {
    let end = Instant::now() + Duration::from_secs(12);
    while !dir.join("desktop-preview-ready").is_file() {
        assert!(
            child.0.try_wait().unwrap().is_none() && Instant::now() < end,
            "native viewer did not see both canvases"
        );
        sleep(Duration::from_millis(100)).await;
    }
}

pub(super) fn ask(id: &Value, generation: i32, canvas: &str, after: Option<i64>) -> Value {
    json!({"operation":"preview","id":id,"generation":generation,"canvas":canvas,"after":after})
}

pub(super) async fn revocation(c: &Client, url: &str, owner: &str, show: &Value) {
    let seat = ok(
        c,
        url,
        owner,
        json!({"operation":"invite","invite":{"name":"临时监看","role":"viewer"}}),
    )
    .await;
    let key = seat["token"].as_str().unwrap();
    let request = ask(show, 1, "landscape", None);
    assert!(ok(c, url, key, request.clone()).await["jpeg"].is_string());
    ok(c,url,owner,json!({"operation":"change_member","id":seat["id"],"change":{"role":"viewer","active":false}})).await;
    assert_eq!(call(c, url, key, request).await.0, StatusCode::UNAUTHORIZED);
}
pub(super) async fn frames(
    c: &Client,
    url: &str,
    token: &str,
    id: &Value,
    generation: i32,
) -> [Value; 2] {
    async fn frame(
        c: &Client,
        url: &str,
        token: &str,
        id: &Value,
        generation: i32,
        canvas: &str,
    ) -> Value {
        let until = Instant::now() + Duration::from_secs(10);
        let mut after = None;
        loop {
            let p = ok(c, url, token, ask(id, generation, canvas, after)).await;
            assert_eq!(&p["show"], id);
            assert_eq!(p["generation"], generation);
            assert_eq!(p["canvas"], canvas);
            if let Some(sample) = p["sample_48k"].as_i64() {
                assert!((0..3000).contains(&p["age_ms"].as_i64().unwrap()));
                if Some(sample) == after {
                    assert!(p["jpeg"].is_null());
                } else {
                    assert!(p["jpeg"].is_string());
                    if let Some(first) = after {
                        assert!(sample > first);
                        return p;
                    }
                    after = Some(sample);
                }
            }
            assert!(
                Instant::now() < until,
                "no advancing {canvas} preview in generation {generation}"
            );
            sleep(Duration::from_millis(120)).await;
        }
    }
    let (wide, tall) = tokio::join!(
        frame(c, url, token, id, generation, "landscape"),
        frame(c, url, token, id, generation, "portrait")
    );
    [wide, tall]
}
pub(super) fn compare(
    tools: &Path,
    dir: &Path,
    prefix: &str,
    offset: usize,
    frames: &[Value; 2],
    control: &Value,
) -> Vec<Value> {
    let mut evidence = Vec::new();
    for (i, frame) in frames.iter().enumerate() {
        let base = format!("{prefix}-{}", offset + i);
        let file = dir.join(format!("{base}.flv"));
        let target = control["delivery"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["destination"] == format!("out{i}"))
            .unwrap();
        assert!(
            target["meter"]["frames"].as_i64().unwrap() > 0
                && target["meter"]["bytes"].as_i64().unwrap() > 0
        );
        let origin = target["source_origin_ms"].as_i64().unwrap();
        let clock = frame["sample_48k"].as_i64().unwrap();
        let at = clock / 48 - origin;
        assert!(at >= 0);
        let probe = Command::new(tools.join("ffprobe"))
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "packet=dts_time",
                "-of",
                "csv=p=0",
            ])
            .arg(&file)
            .output()
            .unwrap();
        assert!(probe.status.success());
        let stamps: Vec<_> = std::str::from_utf8(&probe.stdout)
            .unwrap()
            .lines()
            .map(|s| (s.trim().parse::<f64>().unwrap() * 1000.).round() as i64)
            .collect();
        let (index, pts) = stamps
            .iter()
            .enumerate()
            .min_by_key(|(_, s)| s.abs_diff(at))
            .unwrap();
        assert!(
            pts.abs_diff(at) <= 40,
            "preview at {at}ms outside receiver timestamps for {base}: {pts}"
        );
        let jpeg = STANDARD.decode(frame["jpeg"].as_str().unwrap()).unwrap();
        let thumbnail = dir.join(format!("{base}-preview.jpg"));
        std::fs::write(&thumbnail, &jpeg).unwrap();
        let (w, h) = if i == 0 { (320, 180) } else { (180, 320) };
        let decoded = |path: &Path, filter: &str| {
            let output = Command::new(tools.join("ffmpeg"))
                .args(["-nostdin", "-v", "error", "-xerror", "-i"])
                .arg(path)
                .args([
                    "-vf",
                    filter,
                    "-map",
                    "0:v:0",
                    "-frames:v",
                    "1",
                    "-pix_fmt",
                    "rgb24",
                    "-f",
                    "rawvideo",
                    "-",
                ])
                .output()
                .unwrap();
            assert!(output.status.success());
            assert_eq!(output.stdout.len(), w * h * 3);
            output.stdout
        };
        let remote = decoded(&thumbnail, "null");
        let received = decoded(&file, &format!("select=eq(n\\,{index}),scale={w}:{h}"));
        let error: u64 = remote
            .iter()
            .zip(&received)
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        let mae = error as f64 / remote.len() as f64;
        assert!(
            mae < 10.,
            "remote image differs from the captured {base} programme: {mae}"
        );
        evidence.push(json!({"capture":format!("{base}.flv"),"jpeg":format!("{base}-preview.jpg"),
            "sha256":format!("{:x}",Sha256::digest(jpeg)),"size":[w,h],"generation":frame["generation"],
            "show":frame["show"],"sample_48k":clock,"age_ms":frame["age_ms"],"origin_ms":origin,"expected_pts_ms":at,"receiver_pts_ms":pts,
            "mean_absolute_rgb_error":mae,"delivery_meter":target["meter"]}));
    }
    evidence
}
