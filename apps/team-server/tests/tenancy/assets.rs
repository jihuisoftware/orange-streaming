use super::*;
use orange_avatar::Pack;
pub(super) fn edition(version: &str, model: &str) -> Pack {
    let mut p = orange_avatar::builtin(model).unwrap();
    let mut m: Value = serde_json::from_slice(&p.manifest).unwrap();
    m["id"] = "stage-host".into();
    m["version"] = version.into();
    m["name"] = format!("团队主播 {version}").into();
    p.manifest = serde_json::to_vec(&m).unwrap();
    p
}
fn endpoint(url: &str, digest: &str) -> String {
    format!("{url}/assets/{digest}")
}
pub(super) async fn get(c: &Client, url: &str, key: &str, digest: &str) -> reqwest::Response {
    c.get(endpoint(url, digest))
        .bearer_auth(key)
        .send()
        .await
        .unwrap()
}
pub(super) async fn post(c: &Client, url: &str, key: &str, p: &Pack) -> reqwest::Response {
    let mut bytes = vec![];
    p.write_bundle(&mut bytes).unwrap();
    c.post(endpoint(url, &p.digest()))
        .bearer_auth(key)
        .header(
            "content-type",
            "application/vnd.orange-streaming.character-pack.v1",
        )
        .body(bytes)
        .send()
        .await
        .unwrap()
}
pub(super) async fn isolation(
    c: &Client,
    url: &str,
    admin: &str,
    op: &str,
    viewer: &str,
    foreign: &str,
    room: &Value,
) -> String {
    let p = edition("1", "studio-fox");
    let digest = p.digest();
    let (a, b) = tokio::join!(post(c, url, op, &p), post(c, url, admin, &p));
    for response in [a, b] {
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.json::<Value>().await.unwrap()["digest"], digest);
    }
    for _ in 0..8 {
        let denied = post(c, url, viewer, &p).await;
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);
        assert_eq!(denied.headers()["connection"], "close");
        assert_eq!(
            get(c, url, foreign, &digest).await.status(),
            StatusCode::NOT_FOUND
        );
    }
    let same_version = edition("1", "orange-duck");
    assert_eq!(
        post(c, url, admin, &same_version).await.status(),
        StatusCode::CONFLICT
    );
    // Each team's namespace is independent, even when its public asset name and version match.
    assert_eq!(
        post(c, url, foreign, &same_version).await.status(),
        StatusCode::OK
    );
    assert_eq!(
        get(c, url, admin, &same_version.digest()).await.status(),
        StatusCode::NOT_FOUND
    );
    let vrm = orange_avatar::builtin("seed-san").unwrap();
    assert_eq!(post(c, url, op, &vrm).await.status(), StatusCode::OK);
    let response = get(c, url, viewer, &vrm.digest()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        Pack::from_bundle(&response.bytes().await.unwrap())
            .unwrap()
            .digest(),
        vrm.digest()
    );
    let list = ok(c, url, viewer, json!({"operation":"assets"})).await;
    assert_eq!(list["versions"].as_array().unwrap().len(), 2);
    let choose = |d: &str| json!({"operation":"choose_asset","id":room,"revision":2,"digest":d});
    assert_eq!(
        call(c, url, viewer, choose(&digest)).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(c, url, admin, choose(&same_version.digest())).await.0,
        StatusCode::NOT_FOUND
    );
    let mut bytes = vec![];
    p.write_bundle(&mut bytes).unwrap();
    bytes.pop();
    let broken = c
        .post(endpoint(url, &digest))
        .bearer_auth(op)
        .header(
            "content-type",
            "application/vnd.orange-streaming.character-pack.v1",
        )
        .body(bytes)
        .send()
        .await
        .unwrap();
    assert_eq!(broken.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        ok(c, url, op, choose(&digest)).await["asset"]["digest"],
        digest
    );
    assert_eq!(
        call(c, url, op, choose(&digest)).await.0,
        StatusCode::CONFLICT
    );
    digest
}

pub(super) fn picture(
    tools: &std::path::Path,
    file: &std::path::Path,
    size: (u32, u32),
    expected: &Pack,
    alternate: &Pack,
) -> Value {
    let (w, h) = size;
    let sample = Command::new(tools.join("ffmpeg"))
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(file)
        .args([
            "-map",
            "0:v:0",
            "-frames:v",
            "1",
            "-vf",
            &format!("scale={w}:{h}"),
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .unwrap();
    assert!(sample.status.success());
    assert_eq!(sample.stdout.len(), (w * h * 3) as usize);
    let distance = |p: &Pack| {
        let reference = p.load().unwrap().render(Default::default(), w, h).unwrap();
        let error: u64 = reference
            .pixels()
            .flat_map(|pixel| pixel.0.into_iter().take(3))
            .zip(&sample.stdout)
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        error as f64 / sample.stdout.len() as f64
    };
    let (selected, other) = (distance(expected), distance(alternate));
    assert!(
        selected * 1.5 < other,
        "{} reference errors {selected} / {other}",
        file.display()
    );
    json!({"capture":file.file_name().unwrap().to_str().unwrap(),"size":[w,h],
        "selected_digest":expected.digest(),"selected_mean_absolute_error":selected,
        "alternate_digest":alternate.digest(),"alternate_mean_absolute_error":other})
}
