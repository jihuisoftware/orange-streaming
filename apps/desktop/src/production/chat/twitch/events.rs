use super::*;
use chrono::{DateTime, Utc};

pub(super) fn field(value: &Value) -> Result<&str> {
    value
        .as_str()
        .filter(|v| !v.is_empty() && v.len() <= 256 && v.bytes().all(|b| b.is_ascii_graphic()))
        .ok_or(INVALID)
}

fn scoped(user: &str, value: &Value) -> Result<String> {
    Ok(format!("twitch:{user}:{}", field(value)?))
}

fn notification(msg: &Value, user: &str, subs: &[String; 4]) -> Result<Option<Notice>> {
    let meta = &msg["metadata"];
    let sub = &msg["payload"]["subscription"];
    let event = &msg["payload"]["event"];
    let index = KINDS
        .iter()
        .position(|k| sub["type"] == *k)
        .ok_or(INVALID)?;
    if sub["id"] != subs[index]
        || sub["version"] != "1"
        || meta["subscription_type"] != KINDS[index]
        || meta["subscription_version"] != "1"
        || sub["condition"]["user_id"] != user
        || sub["condition"]["broadcaster_user_id"] != user
        || event["broadcaster_user_id"] != user
    {
        return Err(INVALID);
    }
    let at = field(&meta["message_timestamp"])?
        .parse::<DateTime<Utc>>()
        .map_err(|_| INVALID)?;
    if at.timestamp() > super::super::now() + 60 {
        return Err(INVALID);
    }
    let event = match index {
        0 => {
            // A shared chat may contain the other broadcaster's viewers.
            if !event["source_broadcaster_user_id"].is_null()
                && event["source_broadcaster_user_id"] != user
                || event["chatter_user_id"] == user
            {
                return Ok(None);
            }
            let text = event["message"]["text"].as_str().ok_or(INVALID)?.trim();
            if text.is_empty() || text.chars().count() > 800 || text.chars().any(char::is_control) {
                return Ok(None);
            }
            let author = event["chatter_user_name"]
                .as_str()
                .unwrap_or("观众")
                .chars()
                .filter(|c| !c.is_control())
                .take(96)
                .collect();
            Event::Text {
                id: scoped(user, &event["message_id"])?,
                author_id: scoped(user, &event["chatter_user_id"])?,
                author,
                text: text.to_owned(),
                at,
            }
        }
        1 => Event::Remove(scoped(user, &event["message_id"])?),
        // The notification does not carry the duration of the timeout.
        // Suppress existing messages only. Twitch controls when new ones can arrive.
        2 => Event::Ban {
            author_id: scoped(user, &event["target_user_id"])?,
            at,
            seconds: Some(0),
        },
        _ => return Ok(Some(Notice::Clear(at.timestamp()))),
    };
    Ok(Some(Notice::Event(event)))
}

pub(super) async fn process<'a>(
    msg: &'a Value,
    user: &str,
    subs: &[String; 4],
    out: &Output,
) -> Result<Option<&'a str>> {
    match msg["metadata"]["message_type"].as_str() {
        Some("session_keepalive") => {}
        Some("session_reconnect") => {
            return msg["payload"]["session"]["reconnect_url"]
                .as_str()
                .map(Some)
                .ok_or(INVALID);
        }
        Some("revocation") => return Err(REVOKED),
        Some("notification") => {
            if let Some(event) = notification(msg, user, subs)? {
                out.send(event).await?;
            }
        }
        _ => return Err(INVALID),
    }
    Ok(None)
}
