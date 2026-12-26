//! Only explicitly detached independent studio sessions may survive owner EOF.
//! The locator contains no route keys or media settings. Return only the
//! metadata required by a new authenticated controller for this session.
use crate::{Config, monitor};
use orange_sessions::background::{Locator, Registration};
use serde_json::{Value, json};
use std::{net::SocketAddr, path::PathBuf, sync::Mutex};

pub struct Service {
    address: SocketAddr,
    input: SocketAddr,
    root: PathBuf,
    owner: Mutex<Option<(Registration, bool)>>,
}

impl Service {
    pub fn new(root: PathBuf, address: SocketAddr, input: SocketAddr) -> Self {
        Self {
            root,
            address,
            input,
            owner: Mutex::new(None),
        }
    }
    pub fn active(&self) -> bool {
        self.owner.lock().is_ok_and(|guard| guard.is_some())
    }
    pub fn close(&self) {
        self.owner.lock().unwrap().take();
    }
    pub fn handle(
        &self,
        config: &Config,
        session: &str,
        background: Option<bool>,
    ) -> Result<Value, &'static str> {
        let source = config
            .session
            .as_ref()
            .filter(|s| s.id == session)
            .ok_or("stale session")?;
        if config.preview_only()
            || config.scene.is_none() && config.generated()
            || !self.input.ip().is_loopback()
            || !self.address.ip().is_loopback()
        {
            return Err("invalid studio mode");
        }
        let locator = Locator {
            room: source.room_id,
            session: session.to_owned(),
            addr: self.address,
            token: config.control_token.clone().ok_or("missing control")?,
        };
        let mut owner = self.owner.lock().map_err(|_| "background unavailable")?;
        if let Some(host) = background {
            if host && config.speaking_host().is_none() {
                return Err("invalid studio mode");
            }
            if let Some((registration, initial)) = owner.as_ref() {
                if host != *initial {
                    return Err("studio changed");
                }
                registration
                    .verify(&locator)
                    .map_err(|_| "invalid local locator")?;
            } else {
                let registration = locator
                    .register(&self.root)
                    .map_err(|_| "background unavailable")?;
                *owner = Some((registration, host));
            }
            monitor::report(json!({"studio_handoff":"detached"}));
            return Ok(json!({"background":true,"session_id":session}));
        }
        let (_, host) = owner.as_ref().ok_or("not detached")?;
        let targets: Vec<_> = config
            .destinations
            .iter()
            .map(|t| json!({"canvas":t.canvas,"platform":t.platform}))
            .collect();
        monitor::report(json!({"studio_handoff":"resumed"}));
        // The upstream key only grants access to this local RTMP listener.
        // It never enters the on-disk locator, generic snapshot or history.
        Ok(
            json!({"session_id":session,"room":source.room_id,"host_enabled":host,
            "review_required":config.scene_host.as_ref().is_some_and(|host|host.rundown.review_answers),
            "input":self.input,"input_key":(!config.generated()).then_some(&config.stream_key),
            "targets":targets,"recording_canvas":config.recording.as_ref().and_then(|r|r.canvas)}),
        )
    }
}
