//! On-demand lookup using only the short-lived token of an owner-checked
//! channel. No refresh credentials, chat cursor or arbitrary endpoint input.
use super::{Failure, Google, Value, failure, protocol};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Upcoming,
    Live,
    Ended,
    Inactive,
}

#[derive(Clone)]
pub struct Reader {
    client: reqwest::Client,
    api: String,
    token: String,
    expires: Instant,
    channel: String,
}

impl Google {
    pub fn broadcast_reader(&self) -> Option<Reader> {
        let channel = self.channel.as_ref()?;
        Some(Reader {
            client: self.http.clone(),
            api: self.api.clone(),
            token: self.token.clone(),
            expires: self.expires,
            channel: channel.clone(),
        })
    }
}

impl Reader {
    pub async fn lookup(&self, video: &str) -> Result<State, Failure> {
        if !super::valid_video(video) {
            return Err(protocol());
        }
        if Instant::now() >= self.expires {
            return Err(failure("retry", "token_expired", 0));
        }
        let request = self.client.get(format!("{}/videos", self.api))
            .bearer_auth(&self.token)
            .query(&[("id",video), ("part","snippet,liveStreamingDetails"),
                ("fields","items(id,snippet(channelId,liveBroadcastContent),liveStreamingDetails(actualEndTime))")]);
        parse(&Google::json(request, 0).await?, video, &self.channel)
    }
}

fn parse(body: &Value, video: &str, channel: &str) -> Result<State, Failure> {
    let items = body["items"].as_array().ok_or_else(protocol)?;
    let item = match items.as_slice() {
        [item] => item,
        [] => return Err(failure("error", "video_not_found", 0)),
        _ => return Err(protocol()),
    };
    if item["id"] != video || item["snippet"]["channelId"] != channel {
        return Err(failure("denied", "not_owned_video", 0));
    }
    if item
        .get("liveStreamingDetails")
        .is_some_and(|v| !v.is_object())
    {
        return Err(protocol());
    }
    if let Some(end) = item.pointer("/liveStreamingDetails/actualEndTime") {
        let end = end.as_str().ok_or_else(protocol)?;
        chrono::DateTime::parse_from_rfc3339(end).map_err(|_| protocol())?;
        return Ok(State::Ended);
    }
    match item["snippet"]["liveBroadcastContent"].as_str() {
        Some("live") => Ok(State::Live),
        Some("upcoming") => Ok(State::Upcoming),
        Some("none") => Ok(State::Inactive),
        _ => Err(protocol()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_the_requested_owner_and_video_can_report_live() {
        let mut v =
            json!({"items":[{"id":"v","snippet":{"channelId":"c","liveBroadcastContent":"live"}}]});
        assert_eq!(parse(&v, "v", "c").unwrap(), State::Live);
        assert!(parse(&v, "other", "c").is_err());
        assert!(parse(&v, "v", "other").is_err());
        let extra = v["items"][0].clone();
        v["items"].as_array_mut().unwrap().push(extra);
        assert!(parse(&v, "v", "c").is_err());
        assert_eq!(
            parse(&json!({"items":[]}), "v", "c").unwrap_err().reason,
            "video_not_found"
        );
    }
    #[test]
    fn end_overrides_stale_live_and_bad_fields_are_unknown() {
        let mut v = json!({"items":[{"id":"v","snippet":{"channelId":"c","liveBroadcastContent":"upcoming"}}]});
        assert_eq!(parse(&v, "v", "c").unwrap(), State::Upcoming);
        v["items"][0]["snippet"]["liveBroadcastContent"] = json!("none");
        assert_eq!(parse(&v, "v", "c").unwrap(), State::Inactive);
        v["items"][0]["snippet"]["liveBroadcastContent"] = json!("unknown");
        assert!(parse(&v, "v", "c").is_err());
        v["items"][0]["snippet"]["liveBroadcastContent"] = json!("live");
        v["items"][0]["liveStreamingDetails"] = json!({"actualEndTime":true});
        assert!(parse(&v, "v", "c").is_err());
        v["items"][0]["liveStreamingDetails"] = json!({"actualEndTime":"2026-12-01T00:00:00Z"});
        assert_eq!(parse(&v, "v", "c").unwrap(), State::Ended);
    }
}
