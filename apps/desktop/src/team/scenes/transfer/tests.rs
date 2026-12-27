use super::super::{Done, Package, fetch, upload::publish};
use super::*;
use orange_program::team::{SCENE_MIME, SCENE_PART, SceneVersion};
use sha2::{Digest, Sha256};
use std::io::Write;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};

const CUT: usize = 37_015;

fn fixture() -> (Vec<u8>, SceneVersion) {
    let bytes = (0..SCENE_PART + 97)
        .map(|i| (i % 251) as u8)
        .collect::<Vec<_>>();
    let meta = SceneVersion {
        digest: format!("{:x}", Sha256::digest(&bytes)),
        name: "test".into(),
        bytes: bytes.len() as i64,
        layers: 1,
        media_files: 1,
        host: None,
        needs_capture: false,
    };
    (bytes, meta)
}
async fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    (listener, base)
}
struct Request {
    stream: TcpStream,
    line: String,
    fields: std::collections::HashMap<String, String>,
    body: Vec<u8>,
}

async fn receive(server: &TcpListener) -> Request {
    let (socket, _) = tokio::time::timeout(Duration::from_secs(6), server.accept())
        .await
        .unwrap()
        .unwrap();
    let mut input = BufReader::new(socket);
    let mut line = String::new();
    input.read_line(&mut line).await.unwrap();
    let mut fields = std::collections::HashMap::new();
    loop {
        let mut header = String::new();
        assert!(input.read_line(&mut header).await.unwrap() > 0);
        if header == "\r\n" {
            break;
        }
        let (name, value) = header.split_once(':').unwrap();
        fields.insert(name.to_ascii_lowercase(), value.trim().to_string());
    }
    assert_eq!(fields["authorization"], "Bearer fixture");
    let length = fields
        .get("content-length")
        .map_or(0, |v| v.parse::<usize>().unwrap());
    let mut body = vec![0; length];
    input.read_exact(&mut body).await.unwrap();
    Request {
        stream: input.into_inner(),
        line,
        fields,
        body,
    }
}

impl Request {
    async fn send(mut self, code: u16, extra: &str, length: usize, body: &[u8]) {
        let head = format!(
            "HTTP/1.1 {code} test\r\nConnection: close\r\nContent-Type: {SCENE_MIME}\r\nContent-Length: {length}\r\n{extra}\r\n"
        );
        self.stream.write_all(head.as_bytes()).await.unwrap();
        // A client can close immediately on a rejected response.
        let _ = self.stream.write_all(body).await;
    }
    async fn ack(self, meta: &SceneVersion, offset: usize, published: bool) {
        let receipt = SceneReceipt {
            id: self.fields[UPLOAD_ID].clone(),
            total: meta.bytes as u64,
            offset: offset as u64,
            published: published.then(|| meta.clone()),
        };
        let bytes = serde_json::to_vec(&receipt).unwrap();
        self.send(200, "", bytes.len(), &bytes).await;
    }
}

fn package(bytes: &[u8], meta: &SceneVersion) -> Package {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.write_all(bytes).unwrap();
    Package {
        file,
        meta: meta.clone(),
    }
}

#[tokio::test]
async fn lost_part_and_commit_replies_recover_without_resending_data() {
    let (bytes, meta) = fixture();
    let (listener, base) = listen().await;
    let progress = Arc::<Progress>::default();
    let task = tokio::spawn(publish(
        base,
        "fixture".into(),
        package(&bytes, &meta),
        progress.clone(),
    ));
    let begin = receive(&listener).await;
    let id = begin.fields[UPLOAD_ID].clone();
    assert_eq!(begin.fields[UPLOAD_OPERATION], "open");
    begin.ack(&meta, 0, false).await;
    let first = receive(&listener).await;
    assert_eq!(first.fields[UPLOAD_ID], id);
    assert_eq!(
        first.fields["content-range"],
        format!("bytes 0-{}/{}", SCENE_PART - 1, bytes.len())
    );
    assert_eq!(first.body, bytes[..SCENE_PART]);
    drop(first);
    let resume = receive(&listener).await;
    assert_eq!(resume.fields[UPLOAD_OPERATION], "open");
    resume.ack(&meta, SCENE_PART, false).await;
    let rest = receive(&listener).await;
    assert_eq!(rest.body, bytes[SCENE_PART..]);
    rest.ack(&meta, bytes.len(), false).await;
    let finish = receive(&listener).await;
    assert_eq!(finish.fields[UPLOAD_OPERATION], "finish");
    drop(finish);
    let retry = receive(&listener).await;
    assert_eq!(retry.fields[UPLOAD_OPERATION], "open");
    assert_eq!(retry.fields[UPLOAD_ID], id);
    retry.ack(&meta, bytes.len(), true).await;
    let Done::Published(actual) = task.await.unwrap().unwrap() else {
        panic!()
    };
    assert_eq!(actual, meta);
    assert_eq!(progress.view.lock().unwrap().retries, 2);
}

#[tokio::test]
async fn legacy_upload_is_only_used_when_the_probe_is_unsupported() {
    let (bytes, meta) = fixture();
    let (listener, base) = listen().await;
    let task = tokio::spawn(publish(
        base,
        "fixture".into(),
        package(&bytes, &meta),
        Arc::default(),
    ));
    let open = receive(&listener).await;
    assert!(open.line.contains("/transfer ") && open.body.is_empty());
    open.send(404, "", 0, &[]).await;
    let upload = receive(&listener).await;
    assert!(!upload.line.contains("/transfer "));
    assert_eq!(upload.body, bytes);
    let json = serde_json::to_vec(&meta).unwrap();
    upload.send(200, "", json.len(), &json).await;
    assert!(task.await.unwrap().is_ok());
    for code in [401, 403, 422] {
        let (listener, base) = listen().await;
        let task = tokio::spawn(publish(
            base,
            "fixture".into(),
            package(&bytes, &meta),
            Arc::default(),
        ));
        receive(&listener).await.send(code, "", 0, &[]).await;
        assert!(
            tokio::time::timeout(Duration::from_secs(2), task)
                .await
                .unwrap()
                .unwrap()
                .is_err()
        );
    }
}

#[tokio::test]
async fn interrupted_download_checks_validator_bounds_hash_and_legacy_restart() {
    let (bytes, meta) = fixture();
    let tag = format!("ETag: \"{}\"\r\n", meta.digest);
    for scenario in [
        "resume",
        "old",
        "wrong-offset",
        "wrong-tag",
        "wrong-hash",
        "revoked",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("result.orange-scene");
        let (listener, base) = listen().await;
        let progress = Arc::<Progress>::default();
        let task = tokio::spawn(fetch(
            base,
            "fixture".into(),
            meta.clone(),
            output.clone(),
            progress.clone(),
        ));
        let first = receive(&listener).await;
        assert!(!first.fields.contains_key("range"));
        first.send(200, &tag, bytes.len(), &bytes[..CUT]).await;
        let next = receive(&listener).await;
        assert!(!output.exists());
        assert_eq!(next.fields["range"], format!("bytes={CUT}-"));
        assert_eq!(next.fields["if-range"], format!("\"{}\"", meta.digest));
        let at = if scenario == "wrong-offset" {
            CUT - 1
        } else {
            CUT
        };
        let etag = if scenario == "wrong-tag" {
            "ETag: \"other\"\r\n"
        } else {
            &tag
        };
        let headers = format!(
            "{etag}Content-Range: bytes {at}-{}/{}\r\n",
            bytes.len() - 1,
            bytes.len()
        );
        match scenario {
            "old" => next.send(200, "", bytes.len(), &bytes).await,
            "revoked" => next.send(401, "", 0, &[]).await,
            _ => {
                let mut rest = bytes[CUT..].to_vec();
                if scenario == "wrong-hash" {
                    rest[0] ^= 1;
                }
                next.send(206, &headers, rest.len(), &rest).await;
            }
        }
        let result = tokio::time::timeout(Duration::from_secs(3), task)
            .await
            .unwrap()
            .unwrap();
        if matches!(scenario, "resume" | "old") {
            assert!(result.is_ok());
            assert_eq!(std::fs::read(output).unwrap(), bytes);
        } else {
            assert!(result.is_err());
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        }
        let view = progress.view.lock().unwrap();
        assert_eq!(view.retries, 1);
        assert_eq!(view.restarts, u32::from(scenario == "old"));
    }
}

#[tokio::test]
async fn pause_releases_the_connection_and_cancel_discards_the_private_file() {
    let (bytes, meta) = fixture();
    let (listener, base) = listen().await;
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("resume.orange-scene");
    let progress = Arc::<Progress>::default();
    let task = tokio::spawn(fetch(
        base,
        "fixture".into(),
        meta.clone(),
        output.clone(),
        progress.clone(),
    ));
    let mut first = receive(&listener).await;
    first
        .stream
        .write_all(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {SCENE_MIME}\r\nContent-Length: {}\r\n\r\n",
                bytes.len()
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    first.stream.write_all(&bytes[..CUT]).await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        while progress.view.lock().unwrap().done != CUT as u64 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    progress.paused.send_replace(true);
    let n = tokio::time::timeout(Duration::from_secs(2), first.stream.read(&mut [0; 1]))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(n, 0);
    assert!(
        tokio::time::timeout(Duration::from_millis(80), listener.accept())
            .await
            .is_err()
    );
    progress.paused.send_replace(false);
    let r = receive(&listener).await;
    assert_eq!(r.fields["range"], format!("bytes={CUT}-"));
    task.abort();
    let _ = task.await;
    assert!(!output.exists());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn cancelled_upload_requests_discard_with_the_same_transfer_identity() {
    let (bytes, meta) = fixture();
    let (listener, base) = listen().await;
    let mut library = super::super::Library::default();
    library.begin(&Default::default(), |progress| {
        publish(base, "fixture".into(), package(&bytes, &meta), progress)
    });
    let first = receive(&listener).await;
    let id = first.fields[UPLOAD_ID].clone();
    first.ack(&meta, 0, false).await;
    let r = receive(&listener).await;
    library.transfer.paused.send_replace(true);
    r.ack(&meta, SCENE_PART, false).await;
    assert!(
        tokio::time::timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err()
    );
    library.cancel.take().unwrap().send(()).unwrap();
    let discard = receive(&listener).await;
    assert_eq!(discard.fields[UPLOAD_ID], id);
    assert_eq!(discard.fields[UPLOAD_OPERATION], "discard");
    discard.send(200, "", 0, &[]).await;
    tokio::time::timeout(Duration::from_secs(3), async {
        while library.busy() {
            if let Err(e) = library.poll(&mut String::new()) {
                assert!(e.text.contains("取消"));
                return;
            }
            tokio::task::yield_now().await;
        }
        panic!("cancelled transfer reported success");
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn restarted_service_can_only_rewind_to_zero_and_cannot_skip_a_part() {
    for skip in [false, true] {
        let (bytes, meta) = fixture();
        let (listener, base) = listen().await;
        let progress = Arc::<Progress>::default();
        let task = tokio::spawn(publish(
            base,
            "fixture".into(),
            package(&bytes, &meta),
            progress.clone(),
        ));
        let open = receive(&listener).await;
        if skip {
            open.ack(&meta, SCENE_PART, false).await;
            assert!(
                tokio::time::timeout(Duration::from_secs(1), task)
                    .await
                    .unwrap()
                    .unwrap()
                    .is_err()
            );
            continue;
        }
        open.ack(&meta, 0, false).await;
        receive(&listener).await.ack(&meta, SCENE_PART, false).await;
        let stale = receive(&listener).await;
        assert_eq!(stale.body, bytes[SCENE_PART..]);
        stale.send(409, "", 0, &[]).await;
        let new_service = receive(&listener).await;
        assert_eq!(new_service.fields[UPLOAD_OPERATION], "open");
        new_service.ack(&meta, 0, false).await;
        let restarted = receive(&listener).await;
        assert_eq!(restarted.body, bytes[..SCENE_PART]);
        restarted.ack(&meta, SCENE_PART, false).await;
        let tail = receive(&listener).await;
        assert_eq!(tail.body, bytes[SCENE_PART..]);
        tail.ack(&meta, bytes.len(), false).await;
        let finish = receive(&listener).await;
        assert_eq!(finish.fields[UPLOAD_OPERATION], "finish");
        finish.ack(&meta, bytes.len(), true).await;
        assert!(task.await.unwrap().is_ok());
        assert_eq!(progress.view.lock().unwrap().restarts, 1);
    }
}
