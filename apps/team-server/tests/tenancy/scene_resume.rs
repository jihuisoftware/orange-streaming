//! Real authenticated requests against a disposable PostgreSQL service.
use super::*;
use orange_program::team::{SCENE_PART, UPLOAD_ID, UPLOAD_OPERATION, UPLOAD_SIZE};

const JOB: &str = "11223344556677889900aabbccddeeff";
fn request(
    c: &Client,
    url: &str,
    key: &str,
    hash: &str,
    total: usize,
    op: &str,
) -> reqwest::RequestBuilder {
    c.post(format!("{url}/scenes/{hash}/transfer"))
        .bearer_auth(key)
        .header(UPLOAD_ID, JOB)
        .header(UPLOAD_SIZE, total)
        .header(UPLOAD_OPERATION, op)
}
fn part(
    req: reqwest::RequestBuilder,
    total: usize,
    start: usize,
    data: &[u8],
) -> reqwest::RequestBuilder {
    req.header("content-type", SCENE_MIME)
        .header(
            "content-range",
            format!("bytes {start}-{}/{total}", start + data.len() - 1),
        )
        .body(data.to_vec())
}
async fn receipt(req: reqwest::RequestBuilder) -> Value {
    let response = req.send().await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let value = response.json::<Value>().await.unwrap();
    assert_eq!(value["id"], JOB);
    value
}
async fn status(req: reqwest::RequestBuilder, expected: StatusCode) {
    assert_eq!(req.send().await.unwrap().status(), expected);
}

fn get_range(c: &Client, url: &str, key: &str, hash: &str, range: &str) -> reqwest::RequestBuilder {
    c.get(format!("{url}/scenes/{hash}"))
        .bearer_auth(key)
        .header("range", range)
}
pub(super) async fn transfer(
    c: &Client,
    url: &str,
    op: &str,
    read: &str,
    other: &str,
    hash: &str,
    data: &[u8],
) {
    let n = data.len();
    let make = |who: &str, action: &str| request(c, url, who, hash, n, action);
    let first = || part(make(op, "part"), n, 0, &data[..SCENE_PART]);
    let second = || part(make(op, "part"), n, SCENE_PART, &data[SCENE_PART..]);
    status(make(read, "open"), StatusCode::FORBIDDEN).await;
    assert_eq!(receipt(make(op, "open")).await["offset"], 0);
    status(second(), StatusCode::CONFLICT).await;
    assert_eq!(receipt(first()).await["offset"], SCENE_PART);
    assert_eq!(receipt(make(other, "open")).await["offset"], 0);
    status(make(other, "finish"), StatusCode::CONFLICT).await;
    status(make(op, "finish"), StatusCode::CONFLICT).await;
    assert_eq!(
        get(c, url, read, hash).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(receipt(make(op, "discard")).await["offset"], 0);
    assert_eq!(receipt(make(op, "open")).await["offset"], 0);

    // A damaged final part is not published.
    receipt(first()).await;
    let mut damaged = data[SCENE_PART..].to_vec();
    damaged[0] ^= 1;
    receipt(part(make(op, "part"), n, SCENE_PART, &damaged)).await;
    status(make(op, "finish"), StatusCode::UNPROCESSABLE_ENTITY).await;
    assert_eq!(
        get(c, url, read, hash).await.status(),
        StatusCode::NOT_FOUND
    );

    receipt(first()).await;
    status(first(), StatusCode::CONFLICT).await;
    // A fresh client recovers the offset after losing an acknowledgement.
    let new_client = Client::builder().no_proxy().build().unwrap();
    let resumed = receipt(request(&new_client, url, op, hash, n, "open")).await;
    assert_eq!(resumed["offset"], SCENE_PART);
    assert_eq!(receipt(second()).await["offset"], n);
    assert_eq!(
        get(c, url, read, hash).await.status(),
        StatusCode::NOT_FOUND
    );
    let published = receipt(make(op, "finish")).await;
    assert_eq!(published["published"]["digest"], hash);
    assert_eq!(receipt(make(op, "open")).await, published);
    assert_eq!(receipt(make(op, "finish")).await, published);
    let tag = format!("\"{hash}\"");
    for (a, b) in [
        (0, 1),
        (SCENE_PART - 21, SCENE_PART + 14),
        (SCENE_PART, n),
        (n - 1, n),
    ] {
        let spec = format!("bytes={a}-{}", b - 1);
        let r = get_range(c, url, read, hash, &spec)
            .header("if-range", &tag)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            r.headers()["content-range"],
            format!("bytes {a}-{}/{n}", b - 1)
        );
        assert_eq!(r.headers()["accept-ranges"], "bytes");
        assert_eq!(r.headers()["etag"], tag);
        assert_eq!(r.content_length(), Some((b - a) as u64));
        assert_eq!(&r.bytes().await.unwrap()[..], &data[a..b]);
    }
    let suffix = get_range(c, url, read, hash, "bytes=-9")
        .send()
        .await
        .unwrap();
    assert_eq!(&suffix.bytes().await.unwrap()[..], &data[n - 9..]);
    let fallback = get_range(c, url, read, hash, "bytes=6-")
        .header("if-range", "\"other\"")
        .send()
        .await
        .unwrap();
    assert_eq!(fallback.status(), StatusCode::OK);
    assert_eq!(&fallback.bytes().await.unwrap()[..], data);
    let invalid = get_range(c, url, read, hash, &format!("bytes={n}-"))
        .send()
        .await
        .unwrap();
    assert_eq!(invalid.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(invalid.headers()["content-range"], format!("bytes */{n}"));
    for value in ["bytes=0-1", "bytes=4500000000-"] {
        let outsider = get_range(c, url, other, hash, value).send().await.unwrap();
        assert_eq!(outsider.status(), StatusCode::NOT_FOUND);
        assert!(outsider.headers().get("content-range").is_none());
    }
    println!(
        "SCENE_TRANSFER_CHECK {}",
        json!({"bytes":n,"resumed_at":SCENE_PART,
        "suffix":9,"cross_boundary":35,"same_receipt":true,"corrupt_rejected":true,"discarded":true,
        "unpublished_until_commit":true,"other_team_denied":true,"viewer_upload_denied":true,"etag_fallback":true})
    );
}

pub(crate) async fn pending(c: &Client, url: &str, op: &str, admin: &str) {
    let hash = digest(SAMPLE);
    let n = SAMPLE.len();
    receipt(part(request(c, url, op, &hash, n, "part"), n, 0, SAMPLE)).await;
    // A different member of the same team must not see or commit the staged file.
    assert_eq!(
        receipt(request(c, url, admin, &hash, n, "open")).await["offset"],
        0
    );
    status(
        request(c, url, admin, &hash, n, "finish"),
        StatusCode::CONFLICT,
    )
    .await;
}

pub(crate) async fn demoted(c: &Client, url: &str, op: &str) {
    status(
        request(c, url, op, &digest(SAMPLE), SAMPLE.len(), "finish"),
        StatusCode::FORBIDDEN,
    )
    .await;
}

pub(crate) async fn revoked(c: &Client, url: &str, op: &str, hash: &str) {
    status(
        request(c, url, op, &digest(SAMPLE), SAMPLE.len(), "open"),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    status(
        get_range(c, url, op, hash, "bytes=9-"),
        StatusCode::UNAUTHORIZED,
    )
    .await;
}

pub(super) async fn after_restore(c: &Client, url: &str, read: &str, op: &str, hash: &str) {
    let part = get_range(c, url, read, hash, "bytes=1048576-")
        .send()
        .await
        .unwrap();
    assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
    assert!(!part.bytes().await.unwrap().is_empty());
    status(
        get_range(c, url, op, hash, "bytes=-11"),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    println!(
        "SCENE_RESUME_AUTH {}",
        json!({"different_member_denied":true,"demoted_finish_denied":true,
        "revoked_resume_denied":true,"restored_range":true})
    );
}
