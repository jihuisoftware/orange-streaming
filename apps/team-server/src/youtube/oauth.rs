use super::{Error, Keys};
use std::path::Path;
#[cfg(windows)]
const PREFIX: &[u8] = b"Orange-YouTube-1\0";
#[cfg(windows)]
pub(super) fn load(path: &Path) -> Result<Keys, Error> {
    use std::io::Read;
    let mut bytes = vec![];
    std::fs::File::open(path)?
        .take(131073)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 131072 {
        return Err("invalid YouTube credential file".into());
    }
    let encrypted = bytes
        .strip_prefix(PREFIX)
        .filter(|v| !v.is_empty())
        .ok_or("invalid YouTube credential file")?;
    let plain = orange_credentials::transform(encrypted, false)
        .map_err(|_| "cannot decrypt YouTube credential as this Windows user")?;
    Ok(serde_json::from_slice(&plain).map_err(|_| "invalid sealed YouTube credential")?)
}
#[cfg(windows)]
pub(super) fn save(path: &Path, keys: &Keys) -> Result<(), Error> {
    use std::io::Write;
    let path = std::path::absolute(path)?;
    let mut out =
        tempfile::NamedTempFile::new_in(path.parent().ok_or("missing credential directory")?)?;
    out.write_all(PREFIX)?;
    out.write_all(&orange_credentials::transform(
        &serde_json::to_vec(keys)?,
        true,
    )?)?;
    out.flush()?;
    out.persist_noclobber(path)?;
    Ok(())
}
#[cfg(not(windows))]
pub(super) fn load(_: &Path) -> Result<Keys, Error> {
    Err("use secret-manager environment credentials on non-Windows hosts".into())
}
#[cfg(not(windows))]
pub async fn authorize(_: &Path) -> Result<(), Error> {
    Err("this native credential helper requires Windows".into())
}
#[cfg(windows)]
pub async fn authorize(path: &Path) -> Result<(), Error> {
    let client = std::env::var("ORANGE_YOUTUBE_CLIENT_ID")
        .map_err(|_| "missing ORANGE_YOUTUBE_CLIENT_ID")?;
    let secret = std::env::var("ORANGE_YOUTUBE_CLIENT_SECRET").unwrap_or_default();
    grant(
        path,
        client,
        secret,
        "https://oauth2.googleapis.com/token",
        |url| println!("在本机系统浏览器打开以下 Google 地址，选择直播频道并授予只读权限。\n{url}"),
    )
    .await?;
    println!("已为当前 Windows 用户保存加密授权文件。");
    Ok(())
}
#[cfg(windows)]
async fn grant(
    path: &Path,
    client: String,
    secret: String,
    token_endpoint: &str,
    show: impl FnOnce(reqwest::Url),
) -> Result<(), Error> {
    use axum::{
        Router,
        extract::{Query, State},
        http::StatusCode,
        routing::get,
    };
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use rand::{RngCore, rngs::OsRng};
    use sha2::{Digest, Sha256};
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
        time::Duration,
    };
    use tokio::sync::oneshot;
    if path.exists() {
        return Err("choose a new output file for the authorized account".into());
    }
    let nonce = || -> Result<String, Error> {
        let mut bytes = [0u8; 32];
        OsRng.try_fill_bytes(&mut bytes)?;
        Ok(URL_SAFE_NO_PAD.encode(bytes))
    };
    let verifier = nonce()?;
    let state = nonce()?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let redirect = format!("http://{}/", listener.local_addr()?);
    let mut url = reqwest::Url::parse("https://accounts.google.com/o/oauth2/v2/auth")?;
    url.query_pairs_mut().extend_pairs([
        ("client_id", client.as_str()),
        ("redirect_uri", &redirect),
        ("response_type", "code"),
        ("scope", "https://www.googleapis.com/auth/youtube.readonly"),
        ("access_type", "offline"),
        ("prompt", "consent"),
        ("state", &state),
        (
            "code_challenge",
            &URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())),
        ),
        ("code_challenge_method", "S256"),
    ]);
    struct Pending {
        state: String,
        reply: Mutex<Option<oneshot::Sender<Option<String>>>>,
    }
    async fn received(
        State(p): State<Arc<Pending>>,
        Query(q): Query<HashMap<String, String>>,
    ) -> (StatusCode, &'static str) {
        if q.get("state") != Some(&p.state) {
            return (StatusCode::BAD_REQUEST, "Invalid state.");
        }
        let code = q
            .get("code")
            .filter(|v| !v.is_empty() && v.len() <= 4096)
            .cloned();
        if code.is_none() && !q.contains_key("error") {
            return (StatusCode::BAD_REQUEST, "Missing response.");
        }
        if let Some(tx) = p.reply.lock().expect("callback").take() {
            let _ = tx.send(code);
        }
        (
            StatusCode::OK,
            "Return to Orange Streaming to see the authorization result.",
        )
    }
    let (tx, rx) = oneshot::channel();
    let app = Router::new()
        .route("/", get(received))
        .with_state(Arc::new(Pending {
            state,
            reply: Mutex::new(Some(tx)),
        }));
    let (close, stop) = oneshot::channel();
    let server = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = stop.await;
            })
            .await
    });
    show(url);
    let reply = tokio::time::timeout(Duration::from_secs(300), rx).await;
    let _ = close.send(());
    let _ = tokio::time::timeout(Duration::from_secs(2), server).await;
    let code = reply
        .map_err(|_| "authorization timed out")?
        .map_err(|_| "local callback closed")?
        .ok_or("authorization denied")?;
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .build()?;
    let mut fields = vec![
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("client_id", client.as_str()),
        ("redirect_uri", redirect.as_str()),
        ("code_verifier", verifier.as_str()),
    ];
    if !secret.is_empty() {
        fields.push(("client_secret", secret.as_str()));
    }
    let token = super::Google::json(http.post(token_endpoint).form(&fields), 0)
        .await
        .map_err(|e| e.reason)?;
    let refresh = token["refresh_token"]
        .as_str()
        .filter(|v| !v.is_empty() && v.len() < 16384)
        .ok_or("consent did not return a refresh token")?
        .into();
    save(
        path,
        &Keys {
            client,
            secret,
            refresh,
        },
    )?;
    Ok(())
}
#[cfg(all(test, windows))]
pub(super) async fn verify_loopback_consent() {
    use axum::{Form, Json, Router, routing::post};
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use sha2::{Digest, Sha256};
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let recorded = Arc::new(Mutex::new(String::new()));
    let saved = recorded.clone();
    let app = Router::new().route(
        "/token",
        post(
            move |Form(values): Form<HashMap<String, String>>| async move {
                assert_eq!(values["code"], "fixture-grant");
                assert_eq!(values["grant_type"], "authorization_code");
                assert!(!values.contains_key("client_secret"));
                *saved.lock().unwrap() =
                    URL_SAFE_NO_PAD.encode(Sha256::digest(values["code_verifier"].as_bytes()));
                Json(serde_json::json!({"refresh_token":"fixture-refresh"}))
            },
        ),
    );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("account.bin");
    let output = path.clone();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let helper = tokio::spawn(async move {
        grant(
            &output,
            "client".into(),
            String::new(),
            &format!("http://{address}/token"),
            |url| {
                tx.send(url).unwrap();
            },
        )
        .await
    });
    let args: HashMap<_, _> = rx.await.unwrap().query_pairs().into_owned().collect();
    assert_eq!(
        args["scope"],
        "https://www.googleapis.com/auth/youtube.readonly"
    );
    assert_eq!(args["code_challenge_method"], "S256");
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let callback = &args["redirect_uri"];
    assert!(callback.starts_with("http://127.0.0.1:"));
    let wrong = client
        .get(callback)
        .query(&[("state", "wrong"), ("code", "untrusted")])
        .send()
        .await
        .unwrap();
    assert_eq!(wrong.status(), reqwest::StatusCode::BAD_REQUEST);
    assert!(!path.exists());
    assert!(
        client
            .get(callback)
            .query(&[("state", args["state"].as_str()), ("code", "fixture-grant")])
            .send()
            .await
            .unwrap()
            .status()
            .is_success()
    );
    helper.await.unwrap().unwrap();
    assert_eq!(*recorded.lock().unwrap(), args["code_challenge"]);
    let keys = load(&path).unwrap();
    assert_eq!(keys.refresh, "fixture-refresh");
    assert!(
        !std::fs::read(&path)
            .unwrap()
            .windows(15)
            .any(|w| w == b"fixture-refresh")
    );
    assert!(save(&path, &keys).is_err());
}
