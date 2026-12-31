use serde::Deserialize;
use std::collections::HashSet;
use std::net::SocketAddr;
use url::Url;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub opening_inputs: orange_program::scene::capture::curtain::Opening,
    #[serde(default)]
    pub team_switch: Option<TeamSwitch>,
    #[serde(default)]
    pub local_backup: Option<orange_program::scene::Scene>,
    #[serde(default)]
    pub standby: orange_program::standby::Slate,
    #[serde(default)]
    pub video: orange_program::video::Profile,
    #[serde(default)]
    pub session: Option<orange_sessions::Launch>,
    #[serde(default)]
    pub native: Option<NativeSource>,
    #[serde(default)]
    pub scene_host: Option<NativeSource>,
    #[serde(default)]
    pub test_pattern: Option<orange_program::signal::TestPattern>,
    #[serde(default)]
    pub scene: Option<orange_program::scene::Scene>,
    #[serde(default, deserialize_with = "read_bindings")]
    pub captures: orange_program::scene::capture::Bindings,
    #[serde(default)]
    pub recording: Option<orange_program::recording::Recording>,
    #[serde(default)]
    pub mix: Option<orange_program::mix::Mix>,
    pub listen: SocketAddr,
    pub app: String,
    pub stream_key: String,
    pub destinations: Vec<Destination>,
    /// Keep the preflighted routes reserved, with every publisher off until
    /// an explicit, session-bound studio command selects its first routes.
    #[serde(default)]
    pub defer_publish: bool,
    #[serde(default)]
    pub end_after_secs: Option<u32>,
    #[serde(default)]
    pub control_token: Option<String>,
    #[serde(default)]
    pub control_listen: Option<SocketAddr>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamSwitch {
    pub start_covered: bool,
    pub backup: Option<orange_program::scene::Scene>,
}

// Internally tagged commands buffer map keys as strings. Decode canonical layer IDs.
pub fn read_bindings<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<orange_program::scene::capture::Bindings, D::Error> {
    let map =
        std::collections::BTreeMap::<String, orange_program::scene::capture::Target>::deserialize(
            input,
        )?;
    map.into_iter()
        .map(|(key, value)| {
            let id = key.parse::<u32>().map_err(serde::de::Error::custom)?;
            if id.to_string() != key {
                return Err(serde::de::Error::custom("noncanonical layer ID"));
            }
            Ok((id, value))
        })
        .collect()
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeSource {
    #[serde(default)]
    pub team_programme: Option<orange_program::team::programme::Start>,
    #[serde(default)]
    pub visual_only: bool,
    #[serde(default)]
    pub model_threads: Option<usize>,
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
    pub trust_anchor: Option<orange_credentials::rtmps::TrustAnchor>,
    #[serde(default)]
    pub platform: orange_program::output::Platform,
    #[serde(default)]
    pub canvas: Option<orange_program::canvas::Canvas>,
    pub id: String,
    pub server: String,
    pub stream_key: String,
}

impl Config {
    pub fn host(&self) -> Option<&NativeSource> {
        self.native.as_ref().or(self.scene_host.as_ref())
    }
    pub fn team_programme(&self) -> Option<orange_program::team::programme::Start> {
        self.speaking_host()?.team_programme
    }
    pub fn speaking_host(&self) -> Option<&NativeSource> {
        self.host().filter(|host| !host.visual_only)
    }
    pub fn preview_only(&self) -> bool {
        self.destinations.is_empty() && self.recording.is_none()
    }
    pub fn has_canvas(&self, canvas: orange_program::canvas::Canvas) -> bool {
        self.generated()
            && (self
                .destinations
                .iter()
                .any(|d| d.canvas.unwrap_or_default() == canvas)
                || self.recording.as_ref().and_then(|r| r.canvas) == Some(canvas))
    }
    pub fn clean_canvas(&self) -> Option<orange_program::canvas::Canvas> {
        self.recording
            .as_ref()
            .filter(|r| r.clean)
            .and_then(|r| r.canvas)
    }

    /// A canvas with no public variant must never supply an overview or still.
    pub fn clean_only_canvas(&self) -> Option<orange_program::canvas::Canvas> {
        self.clean_canvas().filter(|&canvas| {
            !self
                .destinations
                .iter()
                .any(|d| d.canvas.unwrap_or_default() == canvas)
        })
    }

    /// Reserve an additional encoder only if stream and clean recording
    /// share a canvas. Keep the private encoder independent of the RTMP device.
    pub fn clean_encoder(
        &self,
    ) -> Option<(
        orange_program::canvas::Canvas,
        orange_program::video::Profile,
    )> {
        let canvas = self.clean_canvas()?;
        self.destinations
            .iter()
            .any(|d| d.canvas.unwrap_or_default() == canvas)
            .then(|| {
                let mut profile = self.video.clone();
                profile.encoder = None;
                (canvas, profile)
            })
    }

    pub fn accepts_recording(&self, r: &orange_program::recording::Recording) -> bool {
        self.clean_canvas()
            .map_or(!r.clean, |canvas| r.clean && r.canvas == Some(canvas))
    }
    pub fn generated(&self) -> bool {
        self.native.is_some() || self.test_pattern.is_some() || self.scene.is_some()
    }

    pub fn mode(&self) -> &'static str {
        if self.scene.is_some() {
            "scene"
        } else if self.test_pattern.is_some() {
            "test_pattern"
        } else if self.native.is_some() {
            "native"
        } else {
            "external"
        }
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.opening_inputs.active()
            && (self.scene.is_none()
                || self.team_switch.is_some()
                || self.session.is_none()
                || self.control_listen.is_none()
                || self.control_token.is_none()
                || self.preview_only()
                || self.opening_inputs.mute().is_some() && self.mix.is_none())
        {
            return Err("开场输入保护需要本机场景、中控和相应调音台");
        }
        self.opening_inputs
            .masks
            .check_outputs(|c| self.has_canvas(c))?;
        self.video.validate()?;
        if self.recording.as_ref().is_some_and(|r| r.clean)
            && (self.scene.is_none()
                || self.team_switch.is_some()
                || self.session.is_none()
                || self.clean_canvas().is_none())
        {
            return Err("净版录像需要本机场景和固定的录像画幅");
        }
        if let Some(seconds) = self.end_after_secs
            && (!(1..=orange_program::end_timer::MAX_SECONDS).contains(&seconds)
                || self.session.is_none()
                || self.team_switch.is_some()
                || self.preview_only()
                || self.control_token.is_none())
        {
            return Err("定时结束需要有效的本机场次、输出和倒计时时长");
        }
        if self.defer_publish
            && (self.recording.is_none()
                || self.destinations.is_empty()
                || self.session.is_none()
                || self.control_token.is_none()
                || self.control_listen.is_none()
                || self.team_switch.is_some()
                || self.generated() && self.scene.is_none())
        {
            return Err("先录后推只适用于配有录像和目标的独立场景或外部接流");
        }
        if self
            .host()
            .and_then(|h| h.model_threads)
            .is_some_and(|n| n > orange_dialogue::thread_limit())
        {
            return Err("模型 CPU 线程数超出本机范围");
        }
        self.standby.validate()?;
        if let Some(scene) = &self.local_backup
            && (!self.generated()
                || self.preview_only()
                || self.team_switch.is_some()
                || self.session.is_none()
                || self.control_token.is_none()
                || orange_program::standby::silent_copy(scene).as_ref() != Ok(scene))
        {
            return Err("本机备用场景无效，请重新选择不含采集和角色的场景");
        }
        if let Some(team) = &self.team_switch {
            if self.scene.is_none()
                || self.control_token.is_some()
                || self.session.is_some()
                || self.preview_only()
            {
                return Err("invalid supervised scene control");
            }
            if !self.captures.is_empty()
                || self
                    .scene
                    .as_ref()
                    .is_some_and(|s| s.layers.iter().any(|l| l.needs_capture()))
            {
                let mut scene = self.scene.clone().ok_or("missing team scene")?;
                if !team.start_covered
                    || self.control_listen.is_some()
                    || self.recording.is_some()
                    || self.mix.is_some()
                    || scene.layers.iter().any(|l| {
                        l.needs_capture()
                            && !matches!(
                                l.input,
                                orange_program::scene::Input::Capture {
                                    standby_on_loss: true,
                                    ..
                                }
                            )
                    })
                {
                    return Err("team capture requires protected layers and covered start");
                }
                scene.bind(self.captures.clone())?;
            }
            if let Some(backup) = &team.backup {
                backup.validate()?;
                if backup.host().is_some()
                    || backup.layers.iter().any(|l| l.needs_capture())
                    || backup.tone
                    || backup
                        .clips()
                        .any(|(_, clip)| !clip.audio.muted || !clip.repeat)
                {
                    return Err("backup must be a portable silent scene");
                }
            }
        }
        if (!self.generated() || self.preview_only()) && self.video != Default::default() {
            return Err("只能为本机播出节目设置视频规格");
        }
        if let Some(mix) = &self.mix
            && (!mix.valid()
                || !self.generated()
                || self.session.is_none()
                || self.control_token.is_none())
        {
            return Err("invalid local audio routing");
        }
        if [
            self.test_pattern.is_some(),
            self.native.is_some(),
            self.scene.is_some(),
        ]
        .into_iter()
        .filter(|v| *v)
        .count()
            > 1
        {
            return Err("choose exactly one programme source");
        }
        if self.host().is_some_and(|h| {
            h.team_programme.is_some_and(|mode| {
                h.visual_only
                    || !h.rundown.scripted(&h.opening)
                    || (mode == orange_program::team::programme::Start::AwaitSegment
                        && !h.opening.is_empty())
            })
        }) {
            return Err("invalid recovery rundown");
        }
        if self.native.as_ref().is_some_and(|h| h.visual_only)
            || self.scene_host.as_ref().is_some_and(|h| {
                h.visual_only
                    && (!h.opening.is_empty()
                        || !h.rundown.items.is_empty()
                        || !h.rundown.opening_gestures.is_empty()
                        || h.model_threads.is_some())
            })
        {
            return Err("invalid visual-only avatar");
        }
        if self.scene_host.is_some() && self.scene.is_none() {
            return Err("scene presenter requires scene mode");
        }
        if let Some(scene) = &self.scene {
            scene.validate()?;
            if scene.guards_capture()
                && self.team_switch.is_none()
                && !self.preview_only()
                && (self.session.is_none() || self.control_token.is_none())
            {
                return Err("来源中断保护需要本机中控");
            }
            if let Some(digest) = scene.host()
                && self
                    .scene_host
                    .as_ref()
                    .and_then(|s| s.asset.content_digest().ok())
                    != Some(digest)
            {
                return Err("角色版本与场景不符");
            }
        }
        if self
            .host()
            .is_some_and(|s| s.rundown.materials.cards.iter().any(|c| !c.approved))
        {
            return Err("unapproved material in broadcast snapshot");
        }
        if self
            .host()
            .is_some_and(|n| n.rundown.validate(true).is_err())
        {
            return Err("invalid programme rundown");
        }
        if self.session.as_ref().is_some_and(|s| !s.valid()) {
            return Err("invalid room session snapshot");
        }
        if self.host().is_some_and(|s| s.name.chars().count() > 128) {
            return Err("invalid character name");
        }
        if self
            .host()
            .is_some_and(|s| s.opening.chars().count() > 2000)
        {
            return Err("opening exceeds 2000 characters");
        }
        if !self.listen.ip().is_loopback() || self.app.is_empty() || self.stream_key.is_empty() {
            return Err("expected loopback ingest and a non-empty application and stream key");
        }
        if let Some(spec) = &self.recording {
            spec.validate(self.generated())?;
            if self.session.is_none() || self.control_token.is_none() {
                return Err("recording requires a controller and session");
            }
        }
        if self.preview_only() && (self.test_pattern.is_some() || self.scene.is_some()) {
            if self.session.is_some() || self.control_token.is_none() {
                return Err("preview requires a controller and no broadcast session");
            }
        } else if self.preview_only() || self.destinations.len() > 16 {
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
            if !self.generated() && dest.canvas.is_some() {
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
            if let Some(anchor) = &dest.trust_anchor {
                anchor.validate(&url)?;
            }
            if !endpoints.insert((url, &dest.stream_key)) {
                return Err("duplicate output endpoint");
            }
        }
        Ok(())
    }
}

impl Destination {
    pub fn url(&self) -> Result<Url, &'static str> {
        orange_program::output::server_url(&self.server, &self.stream_key)
    }

    /// Recognise only explicit loopback targets. Preflight never resolves DNS.
    pub fn loopback(&self) -> bool {
        self.url().is_ok_and(|url| {
            orange_program::output::is_loopback(url.host_str().unwrap_or_default())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clean_view_reserves_only_a_shared_canvas_and_locks_the_picture_for_restarts() {
        use orange_program::{canvas::Canvas, scene::Scene};
        let dir = tempfile::tempdir().unwrap();
        let mut cfg:Config=serde_json::from_value(serde_json::json!({"listen":"127.0.0.1:0","app":"live","stream_key":"unused",
            "scene":Scene::new(1,"Presentation".into()),"control_token":"a".repeat(32),
            "session":{"id":"a".repeat(32),"title":"fixture","actor_key":"scene","revision":1,"room_id":1},
            "recording":{"directory":dir.path(),"canvas":"portrait","clean":true,"segment_seconds":60},
            "destinations":[{"id":"wide","server":"rtmp://127.0.0.1/live","stream_key":"fixture","canvas":"landscape"}]})).unwrap();
        cfg.validate().unwrap();
        assert!(cfg.clean_encoder().is_none());
        cfg.destinations[0].canvas = Some(Canvas::Portrait);
        assert_eq!(cfg.clean_encoder().unwrap().0, Canvas::Portrait);
        let mut spec = cfg.recording.clone().unwrap();
        assert!(cfg.accepts_recording(&spec));
        spec.clean = false;
        assert!(!cfg.accepts_recording(&spec));
        spec.clean = true;
        spec.canvas = Some(Canvas::Landscape);
        assert!(!cfg.accepts_recording(&spec));
        cfg.scene = None;
        cfg.test_pattern = Some(Default::default());
        assert!(cfg.validate().is_err());
        cfg.test_pattern = None;
        assert!(cfg.validate().is_err());
        cfg.recording.as_mut().unwrap().clean = false;
        assert!(!cfg.accepts_recording(&spec));
    }
    #[test]
    fn only_explicit_loopback_is_excluded_from_the_network_estimate() {
        for (host, local) in [
            ("127.0.0.1", true),
            ("127.0.2.12", true),
            ("[::1]", true),
            ("[::ffff:127.0.0.1]", true),
            ("LOCALHOST", true),
            ("localhost.example", false),
            ("10.0.0.3", false),
            ("192.168.1.2", false),
            ("127.0.0.1.invalid", false),
        ] {
            let dest: Destination = serde_json::from_value(serde_json::json!({
                "server":format!("rtmps://{host}:443/live"),"id":"test","stream_key":"secret"
            }))
            .unwrap();
            assert_eq!(dest.loopback(), local, "{host}");
        }
    }
    #[test]
    fn opening_inputs_require_a_controlled_local_scene_and_explicit_choices() {
        use orange_program::scene::{Input, Scene};
        use serde_json::json;
        let mut scene = Scene::new(1, "scene".into());
        scene.add(Input::Pattern).unwrap();
        let mut doc = json!({"listen":"127.0.0.1:0","app":"live","stream_key":"fixture",
            "scene":scene, "control_token":"1".repeat(32), "control_listen":"127.0.0.1:0",
            "session":{"id":"a".repeat(32),"title":"fixture","actor_key":"scene","revision":1,"room_id":1},
            "destinations":[{"id":"wide","server":"rtmp://127.0.0.1/live","stream_key":"fixture"}],
            "opening_inputs":{"picture":{"screens":true,"cameras":false},"audio":{"system":true,"microphone":false}},
            "mix":{}});
        let valid = |v: &serde_json::Value| {
            serde_json::from_value::<Config>(v.clone())
                .unwrap()
                .validate()
        };
        assert_eq!(valid(&doc), Ok(()));
        for field in ["control_token", "control_listen", "session", "scene", "mix"] {
            let mut bad = doc.clone();
            bad.as_object_mut().unwrap().remove(field);
            assert!(valid(&bad).is_err(), "{field}");
        }
        let mut protected = doc.clone();
        let r = json!({"x":0,"y":0,"w":250,"h":1000});
        protected["opening_inputs"]["masks"] = json!({"landscape":[r],"portrait":[]});
        assert_eq!(valid(&protected), Ok(()));
        protected["opening_inputs"]["masks"]["portrait"] = json!([r]);
        assert!(valid(&protected).is_err());
        protected["destinations"][0]["canvas"] = "portrait".into();
        assert!(valid(&protected).is_err());
        protected["opening_inputs"]["masks"]["landscape"] = json!([]);
        assert_eq!(valid(&protected), Ok(()));
        protected["opening_inputs"]["masks"]["portrait"] = json!([r, r]);
        assert!(valid(&protected).is_err());
        protected["opening_inputs"]["masks"]["portrait"] = json!([{"x":0,"y":0,"w":0,"h":1000}]);
        assert!(valid(&protected).is_err());
        doc["opening_inputs"]["audio"]["system"] = false.into();
        doc.as_object_mut().unwrap().remove("mix");
        assert_eq!(valid(&doc), Ok(()));
        doc["team_switch"] = json!({"start_covered":true});
        assert!(valid(&doc).is_err());
        doc["opening_inputs"]["picture"]["camera"] = true.into();
        assert!(serde_json::from_value::<Config>(doc).is_err());
    }

    #[test]
    fn local_backup_requires_silent_copy_and_desktop_controls() {
        use orange_program::scene::{Input, Scene};
        use serde_json::json;
        let mut backup = Scene::new(5, "备用".into());
        backup.add(Input::Pattern).unwrap();
        let mut payload = json!({"listen":"127.0.0.1:0","app":"live","stream_key":"fixture",
            "test_pattern":{},"control_token":"1".repeat(32),"local_backup":backup,
            "session":{"id":"a".repeat(32),"title":"fixture","actor_key":"pattern","revision":1,"room_id":1},
            "destinations":[{"id":"wide","server":"rtmp://127.0.0.1/live","stream_key":"fixture"}]});
        let valid = |doc: &serde_json::Value| {
            serde_json::from_value::<Config>(doc.clone())
                .unwrap()
                .validate()
        };
        assert_eq!(valid(&payload), Ok(()));
        for field in ["control_token", "session", "test_pattern"] {
            let mut bad = payload.clone();
            bad.as_object_mut().unwrap().remove(field);
            assert!(valid(&bad).is_err(), "{field}");
        }
        payload["local_backup"]["tone"] = true.into();
        assert!(valid(&payload).is_err());
        payload["local_backup"]["tone"] = false.into();
        payload["team_switch"] = json!({"start_covered":true});
        assert!(valid(&payload).is_err());
    }
    #[test]
    fn supervised_capture_rejects_uncovered_partial_or_unprotected_launch() {
        use orange_program::scene::{
            Input, Scene,
            capture::{Kind, Target},
        };
        let mut scene = Scene::new(1, "fixture".into());
        let target = Target::Window {
            handle: 1,
            process: 2,
            thread: 3,
            class: "controlled".into(),
        };
        scene
            .add(Input::Capture {
                source: Kind::Window,
                target: Some(target),
                stretch: true,
                standby_on_loss: true,
            })
            .unwrap();
        let mut doc = serde_json::json!({"listen":"127.0.0.1:0","app":"live","stream_key":"fixture",
             "scene":scene,"team_switch":{"start_covered":true},"captures":scene.bindings(),
             "destinations":[{"id":"a","server":"rtmp://127.0.0.1/live","stream_key":"fixture"}]});
        let check = |v: &serde_json::Value| {
            serde_json::from_value::<Config>(v.clone())
                .unwrap()
                .validate()
        };
        assert_eq!(check(&doc), Ok(()));
        let mut missing = doc.clone();
        missing["captures"] = serde_json::json!({});
        assert!(check(&missing).is_err());
        doc["team_switch"]["start_covered"] = false.into();
        assert!(check(&doc).is_err());
        doc["team_switch"]["start_covered"] = true.into();
        doc["team_switch"]["backup"] = serde_json::json!(scene);
        assert!(check(&doc).is_err());
        doc["team_switch"]["backup"] = serde_json::Value::Null;
        if let Input::Capture {
            standby_on_loss, ..
        } = &mut scene.layers[0].input
        {
            *standby_on_loss = false;
        }
        doc["scene"] = serde_json::json!(scene);
        assert!(check(&doc).is_err());
        doc["team_switch"] = serde_json::Value::Null;
        assert!(check(&doc).is_ok());
    }
    #[test]
    fn a_visible_presenter_requires_its_bound_asset_in_scene_mode() {
        use orange_program::scene::{Input, Scene};
        let duck = orange_avatar::Asset::Builtin {
            id: "orange-duck".into(),
        };
        let mut scene = Scene::new(1, "角色".into());
        scene
            .add(Input::Avatar {
                digest: duck.content_digest().unwrap().to_owned(),
            })
            .unwrap();
        let mut doc = serde_json::json!({
            "listen":"127.0.0.1:0","app":"live","stream_key":"demo",
            "control_token":"x".repeat(32),"destinations":[],"scene":scene
        });
        let check = |v: &serde_json::Value| {
            serde_json::from_value::<Config>(v.clone())
                .unwrap()
                .validate()
        };
        assert_eq!(check(&doc), Err("角色版本与场景不符"));
        doc["scene_host"] = serde_json::json!({"asset":{"source":"builtin","id":"copper-fox"}});
        assert_eq!(check(&doc), Err("角色版本与场景不符"));
        doc["scene_host"]["asset"] = serde_json::json!(duck);
        assert_eq!(check(&doc), Ok(()));
        doc["scene_host"]["visual_only"] = serde_json::json!(true);
        assert_eq!(check(&doc), Ok(()));
        doc["scene_host"]["opening"] = serde_json::json!("你好");
        assert_eq!(check(&doc), Err("invalid visual-only avatar"));
        doc["scene_host"]["opening"] = serde_json::json!("");
        doc["scene"] = serde_json::Value::Null;
        assert_eq!(check(&doc), Err("scene presenter requires scene mode"));
    }

    #[test]
    fn preview_is_explicit_and_cannot_register_as_a_broadcast() {
        let mut json = serde_json::json!({
            "listen":"127.0.0.1:0","app":"live","stream_key":"demo",
            "control_token":"x".repeat(32),"destinations":[],"test_pattern":{}
        });
        let check = |v: &serde_json::Value| {
            serde_json::from_value::<Config>(v.clone())
                .unwrap()
                .validate()
        };
        assert!(check(&json).is_ok());
        json["session"] = serde_json::json!({"id":"a".repeat(32),"room_id":1,"revision":1,"title":"test","actor_key":""});
        assert!(check(&json).is_err());
        json["session"] = serde_json::Value::Null;
        json["control_token"] = serde_json::Value::Null;
        assert!(check(&json).is_err());
        json["test_pattern"] = serde_json::Value::Null;
        assert!(check(&json).is_err());
        json["destinations"] = serde_json::json!([{"id":"out","server":"rtmp://localhost/live","stream_key":"k","canvas":"portrait"}]);
        assert!(check(&json).is_err());
        json["test_pattern"] = serde_json::json!({"tone":true});
        assert!(check(&json).is_ok());
        json["native"] = serde_json::json!({"asset":{"source":"builtin","id":"orange-duck"}});
        assert_eq!(check(&json), Err("choose exactly one programme source"));
    }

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
