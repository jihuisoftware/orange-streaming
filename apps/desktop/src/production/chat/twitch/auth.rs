use super::super::status::Report;
use super::*;
use orange_youtube::broadcast::State as Broadcast;
use reqwest::{RequestBuilder, StatusCode, redirect::Policy};
use serde_json::json;

pub(super) struct Client {
    pub(super) http: reqwest::Client,
    pub(super) app: String,
    pub(super) login: String,
    pub(super) oauth: String,
    pub(super) subscriptions: String,
    pub(super) streams: String,
    pub(super) gateway: String,
}

pub(super) struct Token {
    pub(super) access: String,
    refresh: String,
}

pub(super) struct Identity {
    pub(super) user: String,
    remaining: u64,
}

async fn request(builder: RequestBuilder) -> Result<(StatusCode, Value)> {
    let response = builder.send().await.map_err(|_| Lost)?;
    let status = response.status();
    match status.as_u16() {
        401 | 403 => return Err(REVOKED),
        429 => return Err(Stop("Twitch 请求达到限额，请稍后重新连接")),
        500..=599 => return Err(Lost),
        _ => {}
    }
    Ok((status, bounded_json(response).await?))
}

async fn bounded_json(mut response: reqwest::Response) -> Result<Value> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Lost)? {
        if bytes.len() + chunk.len() > 65536 {
            return Err(INVALID);
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| INVALID)
}

fn broadcast_state(body: &Value, owner: &str, login: &str) -> Report {
    match body["data"].as_array().map(Vec::as_slice) {
        Some([]) => Report::Broadcast(Broadcast::Inactive),
        Some([item])
            if item["user_id"] != owner
                || item["user_login"]
                    .as_str()
                    .is_none_or(|s| !s.eq_ignore_ascii_case(login)) =>
        {
            Report::WrongChannel
        }
        Some([item])
            if item["type"] == "live" && item["id"].as_str().is_some_and(|s| !s.is_empty()) =>
        {
            Report::Broadcast(Broadcast::Live)
        }
        _ => Report::Unavailable,
    }
}

fn credential(value: &Value) -> Result<String> {
    value
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 4096 && s.bytes().all(|b| b.is_ascii_graphic()))
        .map(str::to_owned)
        .ok_or(INVALID)
}
fn tokens(value: &Value) -> Result<Token> {
    if value["token_type"]
        .as_str()
        .is_none_or(|s| !s.eq_ignore_ascii_case("bearer"))
    {
        return Err(INVALID);
    }
    Ok(Token {
        access: credential(&value["access_token"])?,
        refresh: credential(&value["refresh_token"])?,
    })
}

impl Client {
    pub(super) fn new(app: String, login: String) -> Result<Self> {
        let http = reqwest::Client::builder()
            .https_only(true)
            .redirect(Policy::none())
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|_| Lost)?;
        Ok(Self {
            http,
            app,
            login,
            oauth: "https://id.twitch.tv/oauth2".into(),
            subscriptions: "https://api.twitch.tv/helix/eventsub/subscriptions".into(),
            streams: "https://api.twitch.tv/helix/streams".into(),
            gateway: GATEWAY.into(),
        })
    }

    pub(super) async fn broadcast(&self, identity: &Identity, access: String) -> Report {
        let Ok(response) = self
            .http
            .get(&self.streams)
            .query(&[("user_id", identity.user.as_str())])
            .header("Client-Id", &self.app)
            .bearer_auth(access)
            .send()
            .await
        else {
            return Report::Unavailable;
        };
        match response.status().as_u16() {
            200 => match bounded_json(response).await {
                Ok(value) => broadcast_state(&value, &identity.user, &self.login),
                Err(_) => Report::Unavailable,
            },
            401 | 403 => Report::Authorization,
            429 => {
                let reset = response
                    .headers()
                    .get("ratelimit-reset")
                    .and_then(|h| h.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok())
                    .map(|timestamp| timestamp.saturating_sub(super::super::now() as u64));
                Report::Limited(reset.unwrap_or(60))
            }
            _ => Report::Unavailable,
        }
    }

    pub(super) fn reconnect<'a>(&self, url: &'a str) -> Result<&'a str> {
        #[cfg(test)]
        if self.gateway.starts_with("ws://127.0.0.1:") && url == format!("{}?resume", self.gateway)
        {
            return Ok(url);
        }
        let parsed = reqwest::Url::parse(url).map_err(|_| INVALID)?;
        if url.len() > 4096
            || parsed.scheme() != "wss"
            || parsed.host_str() != Some("eventsub.wss.twitch.tv")
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.port().is_some()
            || parsed.fragment().is_some()
            || !url.starts_with("wss://eventsub.wss.twitch.tv")
            || url.contains('\\')
            || url.bytes().any(|b| !b.is_ascii_graphic())
        {
            return Err(INVALID);
        }
        Ok(url)
    }

    pub(super) async fn authorize(&self, out: &Output) -> Result<Token> {
        let (status, code) = request(
            self.http
                .post(format!("{}/device", self.oauth))
                .form(&[("client_id", self.app.as_str()), ("scopes", SCOPE)]),
        )
        .await?;
        if status != StatusCode::OK {
            return Err(Stop("请核对 Twitch 公开客户端的 Client ID"));
        }
        let device = credential(&code["device_code"])?;
        let public = code["user_code"]
            .as_str()
            .filter(|s| {
                (1..=32).contains(&s.len())
                    && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
            .ok_or(INVALID)?;
        let lifetime = code["expires_in"]
            .as_u64()
            .filter(|s| (1..=3600).contains(s))
            .ok_or(INVALID)?;
        let mut interval = code["interval"]
            .as_u64()
            .filter(|s| (1..=300).contains(s))
            .ok_or(INVALID)?;
        let expires = Instant::now() + Duration::from_secs(lifetime);
        out.send(Notice::Code(public.to_owned(), expires)).await?;
        timeout_at(expires, async {
            loop {
                tokio::time::sleep(Duration::from_secs(interval)).await;
                let (status, value) =
                    request(self.http.post(format!("{}/token", self.oauth)).form(&[
                        ("client_id", self.app.as_str()),
                        ("scopes", SCOPE),
                        ("device_code", &device),
                        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                    ]))
                    .await?;
                if status == StatusCode::OK {
                    return tokens(&value);
                }
                match value["message"].as_str() {
                    Some("authorization_pending") => {}
                    Some("slow_down") => interval += 5,
                    _ => return Err(Stop("Twitch 授权未完成或已过期，请重新连接")),
                }
            }
        })
        .await
        .map_err(|_| Stop("Twitch 授权码已过期，请重新连接"))?
    }

    pub(super) async fn validate(&self, access: &str) -> Result<Identity> {
        let (status, v) = request(
            self.http
                .get(format!("{}/validate", self.oauth))
                .bearer_auth(access),
        )
        .await?;
        if status != StatusCode::OK
            || v["client_id"] != self.app
            || v["login"]
                .as_str()
                .is_none_or(|s| !s.eq_ignore_ascii_case(&self.login))
        {
            return Err(Stop("Twitch 授权频道或应用不匹配，请核对频道登录名"));
        }
        if v["scopes"]
            .as_array()
            .is_none_or(|scopes| scopes.len() != 1 || scopes[0] != SCOPE)
        {
            return Err(Stop("请仅授权 Twitch 聊天读取权限"));
        }
        let user = events::field(&v["user_id"])?;
        if !user.bytes().all(|b| b.is_ascii_digit()) {
            return Err(INVALID);
        }
        Ok(Identity {
            user: user.to_owned(),
            remaining: v["expires_in"].as_u64().filter(|v| *v > 0).ok_or(REVOKED)?,
        })
    }

    pub(super) async fn maintain(
        &self,
        mut token: Token,
        owner: &Identity,
        tx: watch::Sender<String>,
    ) -> Result<()> {
        let mut remaining = owner.remaining;
        loop {
            let wait = remaining.saturating_sub(120).min(2700);
            tokio::time::sleep(Duration::from_secs(wait)).await;
            let renew = remaining - wait <= 120;
            if renew {
                let (status, v) = request(self.http.post(format!("{}/token", self.oauth)).form(&[
                    ("client_id", self.app.as_str()),
                    ("grant_type", "refresh_token"),
                    ("refresh_token", &token.refresh),
                ]))
                .await?;
                if status != StatusCode::OK {
                    return Err(REVOKED);
                }
                token = tokens(&v)?;
            }
            let current = self.validate(&token.access).await?;
            if current.user != owner.user || (renew && current.remaining <= 120) {
                return Err(REVOKED);
            }
            remaining = current.remaining;
            if renew {
                tx.send(token.access.clone()).map_err(|_| Lost)?;
            }
        }
    }

    pub(super) async fn subscribe(
        &self,
        access: &str,
        user: &str,
        session: &str,
    ) -> Result<[String; 4]> {
        let create = |kind: &'static str| async move {
            let condition = json!({"broadcaster_user_id":user,"user_id":user});
            let (status, v) = request(
                self.http
                    .post(&self.subscriptions)
                    .header("Client-Id", &self.app)
                    .bearer_auth(access)
                    .json(&json!({"type":kind,"version":"1","condition":condition,
                    "transport":{"method":"websocket","session_id":session}})),
            )
            .await?;
            if status != StatusCode::ACCEPTED {
                return Err(Stop("Twitch 订阅未获接受，请检查权限和已有连接"));
            }
            let sub = &v["data"][0];
            if sub["status"] != "enabled"
                || sub["type"] != kind
                || sub["version"] != "1"
                || sub["condition"] != condition
                || sub["transport"]["method"] != "websocket"
                || sub["transport"]["session_id"] != session
            {
                return Err(INVALID);
            }
            Ok(events::field(&sub["id"])?.to_owned())
        };
        let (a, b, c, d) = tokio::try_join!(
            create(KINDS[0]),
            create(KINDS[1]),
            create(KINDS[2]),
            create(KINDS[3])
        )?;
        Ok([a, b, c, d])
    }
}

#[test]
fn status_rejects_wrong_owner_ambiguous_and_incomplete_results() {
    let stream = json!({"id":"42","user_id":"777","user_login":"Owner","type":"live"});
    let check = |body| broadcast_state(&body, "777", "owner");
    assert_eq!(
        check(json!({"data":[stream]})),
        Report::Broadcast(Broadcast::Live)
    );
    assert_eq!(
        check(json!({"data":[]})),
        Report::Broadcast(Broadcast::Inactive)
    );
    assert_eq!(check(json!({"data":[stream,stream]})), Report::Unavailable);
    assert_eq!(check(json!({"error":"unavailable"})), Report::Unavailable);
    for (field, value, result) in [
        ("id", "", Report::Unavailable),
        ("type", "", Report::Unavailable),
        ("user_login", "other", Report::WrongChannel),
        ("user_id", "778", Report::WrongChannel),
    ] {
        let mut item = stream.clone();
        item[field] = json!(value);
        assert_eq!(check(json!({"data":[item]})), result);
    }
}
