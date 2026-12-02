use crate::audience::{self, Error, Event, Failure, Lease, Page, Poll, Source};
use chrono::{DateTime, Utc};
use deadpool_postgres::Pool;
use reqwest::{Client, RequestBuilder, StatusCode, redirect::Policy};
use serde_json::Value;
use std::time::{Duration, Instant};

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Keys {
    client: String,
    secret: String,
    refresh: String,
}
impl Keys {
    fn env() -> Result<Self, Error> {
        if let Some(path) = std::env::var_os("ORANGE_YOUTUBE_TOKEN_FILE") {
            return oauth::load(std::path::Path::new(&path));
        }
        let required = |key| {
            std::env::var(key)
                .ok()
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| format!("missing {key}"))
        };
        Ok(Self {
            client: required("ORANGE_YOUTUBE_CLIENT_ID")?,
            secret: std::env::var("ORANGE_YOUTUBE_CLIENT_SECRET").unwrap_or_default(),
            refresh: required("ORANGE_YOUTUBE_REFRESH_TOKEN")?,
        })
    }
}
mod oauth;
#[cfg(test)]
mod tests;
pub use oauth::authorize;
struct Google {
    http: Client,
    keys: Keys,
    api: String,
    oauth: String,
    token: String,
    expires: Instant,
    channel: Option<String>,
}
fn failure(state: &'static str, reason: &'static str, wait_ms: i64) -> Failure {
    Failure {
        state,
        reason,
        wait_ms,
        reset: false,
    }
}
fn retry(reason: &'static str, tries: i32) -> Failure {
    failure("retry", reason, 1000i64 << tries.clamp(1, 7))
}
fn protocol() -> Failure {
    failure("error", "invalid_response", 0)
}
impl Google {
    fn new(keys: Keys) -> Result<Self, Error> {
        Ok(Self {
            http: Client::builder()
                .timeout(Duration::from_secs(12))
                .connect_timeout(Duration::from_secs(5))
                .redirect(Policy::none())
                .build()?,
            keys,
            api: "https://www.googleapis.com/youtube/v3".into(),
            oauth: "https://oauth2.googleapis.com/token".into(),
            token: String::new(),
            expires: Instant::now(),
            channel: None,
        })
    }
    async fn json(request: RequestBuilder, tries: i32) -> Result<Value, Failure> {
        let mut response = request
            .send()
            .await
            .map_err(|_| retry("network_error", tries))?;
        let status = response.status();
        let after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| {
                s.parse::<i64>().ok().filter(|v| *v >= 0).or_else(|| {
                    DateTime::parse_from_rfc2822(s)
                        .ok()
                        .map(|d| (d.timestamp() - Utc::now().timestamp()).max(0))
                })
            })
            .unwrap_or(0)
            .saturating_mul(1000);
        let mut bytes = vec![];
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| retry("network_error", tries))?
        {
            if bytes.len() + chunk.len() > 4 * 1024 * 1024 {
                return Err(protocol());
            }
            bytes.extend_from_slice(&chunk);
        }
        let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        if status.is_success() {
            return if body.is_object() {
                Ok(body)
            } else {
                Err(protocol())
            };
        }
        let reason = body
            .pointer("/error/errors/0/reason")
            .and_then(Value::as_str)
            .or(body["error"].as_str())
            .unwrap_or("");
        let err = match (status, reason) {
            (_, "liveChatEnded") => failure("ended", "chat_ended", 0),
            (_, "liveChatDisabled" | "liveChatNotFound") => failure("error", "chat_unavailable", 0),
            (_, "invalidPageToken" | "pageTokenInvalid") => Failure {
                reset: true,
                ..retry("cursor_lost", tries)
            },
            (_, "quotaExceeded" | "dailyLimitExceeded") => failure("denied", "api_quota", after),
            (StatusCode::TOO_MANY_REQUESTS, _)
            | (_, "rateLimitExceeded" | "userRateLimitExceeded") => retry("rate_limited", tries),
            (StatusCode::UNAUTHORIZED, _) => failure("retry", "token_expired", 2000),
            (StatusCode::FORBIDDEN, _) | (_, "invalid_grant" | "invalid_client") => {
                failure("denied", "authorization_required", 0)
            }
            (s, _) if s.is_server_error() => retry("provider_unavailable", tries),
            _ => failure("error", "provider_rejected", 0),
        };
        Err(Failure {
            wait_ms: err.wait_ms.max(after).min(365 * 86400 * 1000),
            ..err
        })
    }
    async fn authenticate(&mut self, tries: i32) -> Result<(), Failure> {
        if self.expires <= Instant::now() {
            let mut fields = vec![
                ("grant_type", "refresh_token"),
                ("client_id", self.keys.client.as_str()),
                ("refresh_token", self.keys.refresh.as_str()),
            ];
            if !self.keys.secret.is_empty() {
                fields.push(("client_secret", self.keys.secret.as_str()));
            }
            let reply = Self::json(self.http.post(&self.oauth).form(&fields), tries).await?;
            self.token = reply["access_token"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() < 16384)
                .ok_or_else(protocol)?
                .to_owned();
            let seconds = reply["expires_in"]
                .as_u64()
                .filter(|s| *s > 0)
                .ok_or_else(protocol)?;
            self.expires =
                Instant::now() + Duration::from_secs(seconds.saturating_sub(30).clamp(1, 86400));
            self.channel = None;
        }
        Ok(())
    }
    async fn owns(&mut self, channel: &str, tries: i32) -> Result<bool, Failure> {
        if self.channel.as_deref() == Some(channel) {
            return Ok(true);
        }
        let mut cursor = None::<String>;
        let mut seen = std::collections::HashSet::new();
        loop {
            let mut query = vec![("part", "id"), ("mine", "true"), ("maxResults", "50")];
            if let Some(p) = &cursor {
                query.push(("pageToken", p));
            }
            let reply = self.get("channels", &query, tries).await?;
            if reply["items"]
                .as_array()
                .ok_or_else(protocol)?
                .iter()
                .any(|v| v["id"] == channel)
            {
                self.channel = Some(channel.into());
                return Ok(true);
            }
            let Some(next) = short(&reply["nextPageToken"], 8192) else {
                return Ok(false);
            };
            if !seen.insert(next.to_owned()) {
                return Err(protocol());
            }
            cursor = Some(next.to_owned());
        }
    }
    async fn get(
        &self,
        resource: &str,
        query: &[(&str, &str)],
        tries: i32,
    ) -> Result<Value, Failure> {
        Self::json(
            self.http
                .get(format!("{}/{resource}", self.api))
                .bearer_auth(&self.token)
                .query(query),
            tries,
        )
        .await
    }
    async fn page(&mut self, source: &Source, l: &Lease) -> Result<Page, Failure> {
        self.authenticate(l.failures).await?;
        let (channel, chat) = if let (Some(channel), Some(chat)) = (&l.channel, &l.chat) {
            if !self.owns(channel, l.failures).await? {
                return Err(failure("denied", "channel_changed", 0));
            }
            (channel.clone(), chat.clone())
        } else {
            let video = self
                .get(
                    "videos",
                    &[
                        ("part", "snippet,liveStreamingDetails"),
                        ("id", &source.video),
                    ],
                    l.failures,
                )
                .await?;
            let item = video
                .pointer("/items/0")
                .ok_or_else(|| failure("error", "video_not_found", 0))?;
            let channel = short(&item["snippet"]["channelId"], 256).ok_or_else(protocol)?;
            if item["id"] != source.video || !self.owns(channel, l.failures).await? {
                return Err(failure("denied", "not_owned_video", 0));
            }
            if item
                .pointer("/liveStreamingDetails/actualEndTime")
                .is_some()
            {
                return Err(failure("ended", "chat_ended", 0));
            }
            let chat = item
                .pointer("/liveStreamingDetails/activeLiveChatId")
                .and_then(Value::as_str)
                .filter(|v| !v.is_empty() && v.len() <= 4096)
                .ok_or_else(|| failure("retry", "awaiting_live_chat", 15000))?
                .to_owned();
            (channel.to_owned(), chat)
        };
        let mut q = vec![
            ("part", "snippet,authorDetails"),
            ("liveChatId", chat.as_str()),
            ("maxResults", "200"),
        ];
        if let Some(cursor) = &l.page {
            q.push(("pageToken", cursor));
        }
        let json = self.get("liveChat/messages", &q, l.failures).await?;
        parse(json, channel, chat)
    }
}
fn short(v: &Value, max: usize) -> Option<&str> {
    v.as_str()
        .filter(|v| !v.trim().is_empty() && v.len() <= max)
}
fn parse(json: Value, channel: String, chat: String) -> Result<Page, Failure> {
    let items = json["items"]
        .as_array()
        .filter(|items| items.len() <= 2000)
        .ok_or_else(protocol)?;
    let mut ended = json["offlineAt"].is_string();
    let mut events = vec![];
    for item in items {
        let s = &item["snippet"];
        if s["liveChatId"] != chat {
            return Err(protocol());
        }
        match s["type"].as_str() {
            Some("textMessageEvent") => {
                let text = s
                    .pointer("/textMessageDetails/messageText")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if text.is_empty() || text.chars().count() > 800 || text.contains('\0') {
                    continue;
                }
                let Some(id) = short(&item["id"], 2048) else {
                    return Err(protocol());
                };
                let Some(author_id) = short(&s["authorChannelId"], 256) else {
                    return Err(protocol());
                };
                let author = item
                    .pointer("/authorDetails/displayName")
                    .and_then(Value::as_str)
                    .unwrap_or("观众")
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(96)
                    .collect();
                let at = s["publishedAt"]
                    .as_str()
                    .and_then(|s| s.parse::<DateTime<Utc>>().ok())
                    .ok_or_else(protocol)?;
                events.push(Event::Text {
                    id: id.into(),
                    author_id: author_id.into(),
                    author,
                    text: text.into(),
                    at,
                });
            }
            Some("tombstone" | "messageDeletedEvent" | "messageRetractedEvent") => {
                let target = match s["type"].as_str() {
                    Some("tombstone") => Some(&item["id"]),
                    Some("messageDeletedEvent") => {
                        s.pointer("/messageDeletedDetails/deletedMessageId")
                    }
                    _ => s.pointer("/messageRetractedDetails/retractedMessageId"),
                };
                if let Some(id) = target.and_then(|v| short(v, 2048)) {
                    events.push(Event::Remove(id.into()));
                }
            }
            Some("userBannedEvent") => {
                let d = &s["userBannedDetails"];
                let author_id = short(&d["bannedUserDetails"]["channelId"], 256)
                    .ok_or_else(protocol)?
                    .into();
                let at = s["publishedAt"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(protocol)?;
                let seconds = match d["banType"].as_str() {
                    Some("permanent") => None,
                    Some("temporary") => Some(
                        d["banDurationSeconds"]
                            .as_u64()
                            .or_else(|| d["banDurationSeconds"].as_str()?.parse().ok())
                            .and_then(|v| u32::try_from(v).ok())
                            .ok_or_else(protocol)?,
                    ),
                    _ => return Err(protocol()),
                };
                events.push(Event::Ban {
                    author_id,
                    at,
                    seconds,
                });
            }
            Some("chatEndedEvent") => ended = true,
            _ => {}
        }
    }
    let next = short(&json["nextPageToken"], 8192).map(str::to_owned);
    let wait = json["pollingIntervalMillis"].as_u64().unwrap_or(0);
    if !ended && (next.is_none() || wait == 0 || wait > u64::from(u32::MAX)) {
        return Err(protocol());
    }
    Ok(Page {
        channel,
        chat,
        next,
        wait_ms: wait.clamp(1000, u64::from(u32::MAX)) as i64,
        ended,
        events,
    })
}
pub async fn run(pool: &Pool, team: i64, show: i64, video: &str) -> Result<(), Error> {
    let mut google = Google::new(Keys::env()?)?;
    collect(
        pool,
        &Source {
            team,
            show,
            video: video.into(),
        },
        &mut google,
    )
    .await
}
async fn collect(pool: &Pool, s: &Source, google: &mut Google) -> Result<(), Error> {
    audience::bind(pool, s).await?;
    loop {
        match audience::lease(pool, s).await {
            Ok(Poll::Done) => return Ok(()),
            Ok(Poll::Ready(l)) => {
                let mut result = tokio::time::timeout(Duration::from_secs(55), google.page(s, &l))
                    .await
                    .unwrap_or_else(|_| Err(retry("network_error", l.failures)));
                if let Err(e) = &mut result {
                    if e.reason == "token_expired" {
                        google.expires = Instant::now();
                        google.channel = None;
                        if l.failures >= 2 {
                            e.state = "denied";
                            e.reason = "authorization_required";
                        }
                    }
                    if e.reset && l.page.is_none() {
                        e.reset = false;
                        e.state = "error";
                    }
                }
                if audience::commit(pool, s, &l, result).await.is_err() {
                    eprintln!("chat checkpoint unavailable");
                }
            }
            Ok(Poll::Wait) => {}
            Err(_) => {
                eprintln!("chat database unavailable");
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }
        tokio::select! {_=tokio::signal::ctrl_c()=>return Ok(()),_=tokio::time::sleep(Duration::from_secs(1))=>{}}
    }
}
