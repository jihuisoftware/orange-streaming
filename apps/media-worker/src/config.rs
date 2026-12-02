use serde::Deserialize;
use std::collections::HashSet;
use std::net::SocketAddr;
use url::Url;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub session: Option<orange_sessions::Launch>,
    #[serde(default)]
    pub native: Option<NativeSource>,
    pub listen: SocketAddr,
    pub app: String,
    pub stream_key: String,
    pub destinations: Vec<Destination>,
    #[serde(default)]
    pub control_token: Option<String>,
    #[serde(default)]
    pub control_listen: Option<SocketAddr>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeSource {
    #[serde(default)]
    pub rundown: orange_program::rundown::Rundown,
    #[serde(default)]
    pub name: String,
    pub asset: orange_avatar::Asset,
    #[serde(default)]
    pub opening: String,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Destination {
    #[serde(default)]
    pub canvas: Option<orange_program::canvas::Canvas>,
    pub id: String,
    pub server: String,
    pub stream_key: String,
}

impl Config {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self
            .native
            .as_ref()
            .is_some_and(|s| s.rundown.materials.cards.iter().any(|c| !c.approved))
        {
            return Err("unapproved material in broadcast snapshot");
        }
        if self
            .native
            .as_ref()
            .is_some_and(|n| n.rundown.validate(true).is_err())
        {
            return Err("invalid programme rundown");
        }
        if self.session.as_ref().is_some_and(|s| !s.valid()) {
            return Err("invalid room session snapshot");
        }
        if self
            .native
            .as_ref()
            .is_some_and(|s| s.name.chars().count() > 128)
        {
            return Err("invalid character name");
        }
        if self
            .native
            .as_ref()
            .is_some_and(|s| s.opening.chars().count() > 2000)
        {
            return Err("opening exceeds 2000 characters");
        }
        if !self.listen.ip().is_loopback() || self.app.is_empty() || self.stream_key.is_empty() {
            return Err("expected loopback ingest and a non-empty application and stream key");
        }
        if self.destinations.is_empty() || self.destinations.len() > 16 {
            return Err("expected 1 to 16 destinations");
        }
        let mut ids = HashSet::new();
        if self
            .control_listen
            .is_some_and(|addr| !addr.ip().is_loopback() || self.control_token.is_none())
        {
            return Err("management requires a loopback socket and control token");
        }
        if self
            .control_token
            .as_ref()
            .is_some_and(|s| s.len() < 32 || s.len() > 256)
        {
            return Err("invalid control token length");
        }
        let mut endpoints = HashSet::new();
        for dest in &self.destinations {
            if self.native.is_none() && dest.canvas.is_some() {
                return Err("external programme uses its original canvas");
            }
            if dest.id.is_empty()
                || dest.id.len() > 64
                || !dest
                    .id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                || !ids.insert(&dest.id)
            {
                return Err("destination IDs must be unique ASCII identifiers");
            }
            let url = dest.url()?;
            if !endpoints.insert((url, &dest.stream_key)) {
                return Err("duplicate output endpoint");
            }
        }
        Ok(())
    }
}

impl Destination {
    pub fn url(&self) -> Result<Url, &'static str> {
        let mut url = Url::parse(&self.server).map_err(|_| "invalid output server URL")?;
        if !matches!(url.scheme(), "rtmp" | "rtmps")
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || url.query().is_some()
            || url.path().trim_matches('/').is_empty()
            || self.stream_key.is_empty()
        {
            return Err("expected RTMP(S) server/application and a separate stream key");
        }
        let path = url.path().trim_end_matches('/').to_owned();
        url.set_path(&path);
        if matches!(
            (url.scheme(), url.port()),
            ("rtmp", Some(1935)) | ("rtmps", Some(443))
        ) {
            url.set_port(None).map_err(|_| "invalid server port")?;
        }
        Ok(url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_duplicate_publishers_after_default_port_and_path_normalization() {
        let config: Config = serde_json::from_value(serde_json::json!({
            "listen":"127.0.0.1:0","app":"live","stream_key":"sample",
            "destinations":[{"id":"a","server":"rtmp://localhost/live/","stream_key":"key"},
            {"id":"b","server":"rtmp://localhost:1935/live","stream_key":"key"}]
        }))
        .unwrap();
        assert_eq!(config.validate(), Err("duplicate output endpoint"));
    }
}
