mod automation;
mod curtain;
#[cfg(test)]
mod take_mix_tests;
pub(crate) use automation::clock::Deadline;
mod levels;
mod media_cue;
pub(crate) mod playlist;
mod preload;
mod quality;
mod slides;
mod text;
mod timers;
use orange_avatar::layer::{Feed as HostFeed, Frame as HostFrame};
use orange_program::canvas::Canvas;
use orange_program::mix::{MediaBuses, memory::Edit as MixRecall};
#[cfg(test)]
use orange_program::monitor_feed::SAMPLES;
use orange_program::scene::automation::Phase;
use orange_program::scene::media::{Playback, Transport};
use orange_program::scene::transition::Transition;
use orange_program::scene::{Compositor, ImageStore, Input, Pictures, Scene};
use orange_program::video::{Profile, Rate, Resolution};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, Weak};

/// Both canvases and the audio send always move together.
pub struct Prepared {
    pub(crate) mix_recall: Option<MixRecall>,
    // Set on the first accepted programme frame, never during preload.
    motion_origin: Option<u64>,
    timer_revision: u64,
    resolution: Resolution,
    rate: Rate,
    tone_delay: orange_program::mix::Delay,
    pub scene: Scene,
    pub transition: Transition,
    inputs: orange_capture::Inputs,
    timing: orange_program::scene::timing::History,
    held: curtain::Pictures,
    sampled: orange_capture::Snapshot,
    quality: quality::Log,
    players: orange_capture::player::Players,
    host: Option<Arc<HostFeed>>,
    host_frame: Option<HostFrame>,
    wide: Compositor,
    tall: Compositor,
}
impl Prepared {
    pub fn assets(
        scene: &Scene,
        video: &Profile,
    ) -> Result<(orange_capture::player::Players, Compositor, Compositor), &'static str> {
        let pictures = if scene.needs_pictures() {
            let profile = crate::user_data().map_err(|_| "无法定位场景图片库")?;
            ImageStore::new(&profile).load(scene)?
        } else {
            Pictures::default()
        };
        let mut players = orange_capture::player::Players::default();
        if scene.clips().next().is_some() {
            let profile = crate::user_data().map_err(|_| "无法定位媒体库")?;
            players.sync_profile(&ImageStore::new(&profile), scene, video)?;
            players.prepare(std::time::Duration::from_secs(10))?;
        }
        Ok((
            players,
            Compositor::at_resolution(
                scene,
                Canvas::Landscape,
                false,
                &pictures,
                video.resolution,
            )?,
            Compositor::at_resolution(scene, Canvas::Portrait, false, &pictures, video.resolution)?,
        ))
    }
    pub fn new(scene: Scene, switcher: Option<&Switcher>) -> Result<Self, &'static str> {
        let default = Profile::default();
        let profile = switcher.map_or(&default, |s| &s.profile);
        Self::with_profile(scene, switcher, profile)
    }
    pub fn with_profile(
        scene: Scene,
        switcher: Option<&Switcher>,
        profile: &Profile,
    ) -> Result<Self, &'static str> {
        Self::load(scene, switcher, profile, true)
    }
    fn load(
        scene: Scene,
        switcher: Option<&Switcher>,
        profile: &Profile,
        open_inputs: bool,
    ) -> Result<Self, &'static str> {
        let (players, wide, tall) = Self::assets(&scene, profile)?;
        let mut inputs = orange_capture::Inputs::default();
        if open_inputs {
            inputs.sync_in(scene.bindings(), switcher.and_then(|s| s.scope.as_ref()));
        }
        let prepared = Self {
            mix_recall: None,
            motion_origin: None,
            timer_revision: 0,
            resolution: profile.resolution,
            rate: profile.rate,
            tone_delay: Default::default(),
            transition: Transition::default(),
            players,
            host: None,
            host_frame: None,
            inputs,
            held: Default::default(),
            sampled: Default::default(),
            quality: quality::Log::new(switcher.and_then(|s| s.reporter.clone())),
            timing: Default::default(),
            wide,
            tall,
            scene,
        };
        // Supervised device scenes start covered. Keep the backup clock
        // running even if the device vanished after preflight.
        if open_inputs && !switcher.is_some_and(|s| s.protected_start) {
            prepared
                .inputs
                .wait_ready(std::time::Duration::from_secs(5))?;
            prepared.inputs.check_sizes(&prepared.scene)?;
        }
        let mut prepared = prepared;
        if let Some(key) = prepared.scene.host() {
            let s = switcher.ok_or("本场未绑定虚拟形象")?;
            if s.canvases.iter().any(|&c| prepared.scene.shows_host(c)) {
                let feed = s.renderer(key)?;
                feed.wait_ready(std::time::Duration::from_secs(9))
                    .map_err(|_| "角色预加载失败，请检查素材和渲染进程")?;
                prepared.host = Some(feed);
            }
        }
        Ok(prepared)
    }
    pub fn backup_ready(&self, sample: u64) -> bool {
        self.players.backup_ready(sample)
            && self
                .scene
                .clips()
                .all(|(id, _)| self.sampled.frames.contains_key(&id))
    }
    pub fn has_host(&self) -> bool {
        self.host.is_some()
    }
    pub fn host_pid(&self) -> Option<u32> {
        self.host_frame.as_ref().map(|f| f.pid)
    }
    fn pose(&mut self, request: crate::gestures::Picture) -> bool {
        if let Some(feed) = &self.host {
            feed.request(request.pose);
        }
        if let Some(frame) = &self.host_frame {
            let (picture, matched) = frame.for_live(request.pose, request.earliest);
            self.scene.place_host(&mut self.sampled.frames, picture);
            return matched;
        }
        false
    }
    pub fn paint_credit(&self, canvas: Canvas, pixels: &mut [u8]) -> orange_avatar::Result<()> {
        if self.scene.shows_host(canvas)
            && let Some(label) = self.host_frame.as_ref().and_then(|f| f.credit.as_ref())
        {
            let (w, h) = self.resolution.size(canvas);
            label.paint_rgba(w, h, pixels)?;
        }
        Ok(())
    }
    fn sample_inputs(&mut self, sample: u64, track: bool) {
        self.motion_origin.get_or_insert(sample);
        self.sampled = self.inputs.sample_for(&self.scene);
        if track {
            self.quality.observe(&self.scene, &self.sampled, sample);
        }
        self.host_frame = self.host.as_ref().and_then(|f| f.latest().ok());
    }

    fn sample<const N: usize>(
        &mut self,
        switcher: Option<&Switcher>,
        sample: u64,
        pcm: &mut MediaBuses<N>,
        incoming: Option<&Self>,
        delay_ms: u16,
    ) {
        if let Some(s) = switcher
            && let Some((layer, op)) = s.state.lock().unwrap().command.take()
        {
            self.players.control(layer, op);
        }
        let mut tone = [0; N];
        self.scene.audio(sample, &mut tone);
        self.tone_delay.apply(delay_ms, &mut tone);
        pcm.fill(tone.map(i32::from));
        self.players.sample_outputs(
            sample,
            &mut self.sampled.frames,
            pcm,
            incoming.map(|s| &s.players),
            delay_ms,
        );
        if let Some(s) = switcher {
            let mut state = s.state.lock().unwrap();
            // Supervised programmes and preview do not run local automation,
            // but their read-only clock snapshots still follow the frame.
            state.automation.clock = sample;
            // The outgoing instance keeps its last anchors during a dissolve.
            // A preloaded or incoming scene starts with its own defaults.
            if state.applying.is_none() && self.timer_revision != state.timers.revision {
                for (id, anchor) in state.timers.anchors() {
                    self.wide.retime(id, anchor);
                    self.tall.retime(id, anchor);
                }
                self.timer_revision = state.timers.revision;
            }
            state.host_present = self.has_host();
            state.host_pid = self.host_pid();
            state.host_sample = self.host_frame.as_ref().map(|f| f.sample);
            state.media = self.players.statuses();
            // A scene without file playback has no transport clock. Its
            // status must remain stable across rejected or duplicate takes.
            state.media_sample = if state.media.is_empty() {
                None
            } else {
                Some(sample)
            };
            state.capture_readings.clear();
            state
                .capture_readings
                .extend(self.quality.tracker.readings());
            if state.instances != self.sampled.instances {
                state.instances.clone_from(&self.sampled.instances);
            }
            if state.issues != self.sampled.issues {
                state.issues.clone_from(&self.sampled.issues);
            }
        }
    }
    fn time_captures(&mut self, sample: u64, covered: bool) {
        self.held.before_delay(&mut self.sampled.frames);
        if covered {
            self.timing.clear();
        } else {
            self.timing.apply(
                &self.scene,
                sample,
                self.rate,
                &mut self.sampled.frames,
                &self.sampled.instances,
            );
            self.held.paint(&mut self.sampled.frames, &mut self.timing);
        }
    }
    fn clean_frame(&self, canvas: Canvas, frame: &mut [u8]) {
        match canvas {
            Canvas::Landscape => &self.wide,
            Canvas::Portrait => &self.tall,
        }
        .clean_frame(frame);
    }
    pub fn paint(&mut self, canvas: Canvas, sample: u64, frame: &mut [u8]) {
        match canvas {
            Canvas::Landscape => &mut self.wide,
            Canvas::Portrait => &mut self.tall,
        }
        .render_scene(
            sample,
            orange_program::scene::motion::Clock::Running(
                sample.saturating_sub(self.motion_origin.unwrap_or(sample)),
            ),
            frame,
            &self.sampled.frames,
            |layer| self.players.presentation(layer),
        );
    }
}

/// The outgoing scene remains live until the last transition sample.
/// Only one pair of scenes can be active, even if a controller retries.
pub struct OnAir {
    pub current: Prepared,
    outgoing: Option<Prepared>,
    start: u64,
    scratch: Vec<u8>,
}
impl OnAir {
    pub fn new(current: Prepared) -> Self {
        Self {
            current,
            outgoing: None,
            start: 0,
            scratch: Vec::new(),
        }
    }
    pub fn advance<const N: usize>(
        &mut self,
        switcher: Option<&Switcher>,
        sample: u64,
        pcm: &mut MediaBuses<N>,
        delay_ms: u16,
    ) -> bool {
        let changed = self.sample_inputs(switcher, sample, |s| s.begin_frame(sample));
        self.sample_media(switcher, sample, pcm, delay_ms);
        changed
    }

    pub fn sample_inputs(
        &mut self,
        switcher: Option<&Switcher>,
        sample: u64,
        select: impl FnOnce(&Switcher) -> Option<Prepared>,
    ) -> bool {
        let mut changed = false;
        if let Some(mut next) = switcher.and_then(select) {
            self.start = sample;
            self.current.quality.finish();
            if next.transition.samples() > 0 {
                next.players.continue_from(&mut self.current.players);
                let (w, h) = self.current.resolution.size(Canvas::Landscape);
                self.scratch.resize((w * h * 4) as usize, 0);
                self.outgoing = Some(std::mem::replace(&mut self.current, next));
            } else {
                self.current = next;
            }
            changed = true;
        }
        self.current.sample_inputs(sample, switcher.is_some());
        let elapsed = sample - self.start;
        if self.outgoing.is_some() && elapsed >= self.current.transition.samples() {
            self.outgoing = None;
            changed = true;
        }
        if let Some(old) = &mut self.outgoing {
            old.sample_inputs(sample, false);
            changed = true;
        }
        changed
    }

    pub fn sample_media<const N: usize>(
        &mut self,
        switcher: Option<&Switcher>,
        sample: u64,
        pcm: &mut MediaBuses<N>,
        delay_ms: u16,
    ) {
        self.current.sample(switcher, sample, pcm, None, delay_ms);
        if let Some(old) = &mut self.outgoing {
            let elapsed = sample - self.start;
            let mut audio = [[0; N]; 3];
            old.sample(None, sample, &mut audio, Some(&self.current), delay_ms);
            for (a, b) in audio.iter().zip(pcm) {
                self.current.transition.mix(elapsed, a, b);
            }
        }
    }
    // Called only after checking source health. Delayed pictures must never
    // conceal a missing input or outlive a standby transition.
    pub fn time_captures(&mut self, sample: u64, covered: bool, switcher: Option<&Switcher>) {
        self.current.time_captures(sample, covered);
        if let Some(old) = &mut self.outgoing {
            old.time_captures(sample, covered);
        }
        if let Some(s) = switcher {
            let mut state = s.state.lock().unwrap();
            if state.delays != self.current.timing.status {
                state.delays.clone_from(&self.current.timing.status);
            }
        }
    }
    pub fn capture_loss(
        &self,
        canvases: &[Canvas],
    ) -> Option<orange_program::scene::capture::Loss> {
        let loss = |p: &Prepared| p.scene.capture_guard(canvases, &p.sampled.frames);
        loss(&self.current).or_else(|| self.outgoing.as_ref().and_then(loss))
    }
    pub fn host_pid(&self) -> Option<u32> {
        // Cancel speech immediately on departure. New hosts start speaking
        // only when fully visible. A shared presenter keeps the same clock.
        if self.outgoing.as_ref().is_some_and(|old| !old.has_host()) {
            return None;
        }
        self.current.host_pid()
    }
    pub fn presenter(&self) -> Option<(u32, orange_avatar::Gestures)> {
        let frame = self.current.host_frame.as_ref()?;
        Some((frame.pid, frame.gestures))
    }
    pub fn host_pose(&mut self, sample: u64, mouth: u8) {
        self.live_pose(crate::gestures::Picture {
            pose: orange_avatar::layer::pose(sample, mouth),
            earliest: 0,
        });
    }
    pub fn live_pose(&mut self, request: crate::gestures::Picture) -> bool {
        let matched = self.current.pose(request);
        if let Some(old) = &mut self.outgoing {
            if self.current.has_host() {
                if let Some(frame) = &self.current.host_frame {
                    let (picture, _) = frame.for_live(request.pose, request.earliest);
                    old.scene.place_host(&mut old.sampled.frames, picture);
                }
            } else {
                old.pose(crate::gestures::Picture {
                    pose: orange_avatar::layer::pose(request.pose.sample_48k, 0),
                    earliest: 0,
                });
            }
        }
        matched
    }
    pub fn paint(&mut self, canvas: Canvas, sample: u64, pixels: &mut [u8]) {
        self.current.paint(canvas, sample, pixels);
        if let Some(old) = &mut self.outgoing {
            old.paint(canvas, sample, &mut self.scratch);
            self.current.transition.paint_at(
                sample - self.start,
                self.current.resolution.size(canvas).0 as usize,
                &self.scratch,
                pixels,
                self.current.rate,
            );
        }
    }
    /// Call after paint on this canvas. Both views see exactly the same
    /// sampled inputs, live overrides, privacy masks and transition time.
    pub fn paint_clean(&mut self, canvas: Canvas, sample: u64, pixels: &mut [u8]) {
        self.current.clean_frame(canvas, pixels);
        if let Some(old) = &self.outgoing {
            old.clean_frame(canvas, &mut self.scratch);
            self.current.transition.paint_at(
                sample - self.start,
                self.current.resolution.size(canvas).0 as usize,
                &self.scratch,
                pixels,
                self.current.rate,
            );
        }
    }
    pub fn paint_credit(&self, canvas: Canvas, pixels: &mut [u8]) -> orange_avatar::Result<()> {
        if let Some(old) = &self.outgoing
            && !self.current.scene.shows_host(canvas)
        {
            return old.paint_credit(canvas, pixels);
        }
        self.current.paint_credit(canvas, pixels)
    }
}

pub enum Stage {
    Ready(Box<Prepared>),
    AlreadyAccepted(u64),
}

struct Applying {
    mix_recall: Option<MixRecall>,
    scene: Scene,
    transition: Transition,
    start: u64,
    elapsed: u64,
}
#[derive(Default)]
struct State {
    scene_start: u64,
    timers: timers::Bank,
    texts: text::Bank,
    slides: slides::Bank,
    levels: levels::Bank,
    curtain: curtain::Bank,
    host_present: bool,
    host_pid: Option<u32>,
    host_sample: Option<u64>,
    media: Vec<Playback>,
    media_sample: Option<u64>,
    command: Option<(u32, Transport)>,
    media_revision: u64,
    cue: media_cue::Bank,
    instances: std::collections::BTreeMap<u32, u64>,
    capture_readings: Vec<orange_program::scene::capture::health::Reading>,
    delays: std::collections::BTreeMap<u32, orange_program::scene::timing::Status>,
    issues: std::collections::BTreeMap<u32, &'static str>,
    take_failed: bool,
    version: u64,
    active: Option<(Scene, u64)>,
    recent: orange_program::scene::recall::Recent,
    preload: Option<preload::Slot>,
    automation: automation::Automation,
    playlist: playlist::Playlist,
    pending: Option<Prepared>,
    applying: Option<Applying>,
    last_mix_recall: Option<MixRecall>,
    mix_take_failed: bool,
    last_transition: Transition,
}

impl State {
    // A layer has a single source kind for its entire visit.
    fn visual_link(&self, layer: u32) -> orange_program::scene::automation::Link {
        self.automation
            .visual_link(layer)
            .or_else(|| self.playlist.visual_link(layer))
            .unwrap_or_default()
    }
}

/// One outstanding take. The worker acknowledges only after publishing all
/// variants, and retries of the same revision never advance the sequence twice.
#[derive(Default)]
pub struct Switcher {
    reporter: Option<orange_sessions::Reporter>,
    protected_start: bool,
    scope: Option<orange_capture::Scope>,
    profile: Profile,
    asset: Option<orange_avatar::Asset>,
    feed: Mutex<Weak<HostFeed>>,
    canvases: Vec<Canvas>,
    clean_only: Option<Canvas>,
    state: Mutex<State>,
    preparing: Mutex<()>,
    load_next: tokio::sync::Notify,
    pub(crate) playlist_stop: playlist::StopSignal,
}
impl Switcher {
    pub fn with_history(mut self, reporter: Option<orange_sessions::Reporter>) -> Self {
        self.reporter = reporter;
        self
    }
    pub fn new(config: &crate::config::Config) -> Self {
        Self {
            state: Mutex::new(State {
                curtain: curtain::Bank::opening(
                    config.opening_inputs.picture,
                    &config.opening_inputs.masks,
                ),
                ..Default::default()
            }),
            protected_start: config.team_switch.as_ref().is_some_and(|s| s.start_covered)
                && config.scene.as_ref().is_some_and(Scene::guards_capture),
            #[cfg(not(any(windows, unix)))]
            scope: None,
            #[cfg(any(windows, unix))]
            scope: config.control_token.as_ref().map(|key| {
                orange_capture::Scope::new(key, std::env::current_exe().unwrap_or_default())
            }),
            profile: config.video.clone(),
            asset: config.scene_host.as_ref().map(|h| h.asset.clone()),
            clean_only: config
                .clean_canvas()
                .filter(|_| config.clean_encoder().is_none()),
            canvases: [Canvas::Landscape, Canvas::Portrait]
                .into_iter()
                .filter(|&c| config.preview_only() || config.has_canvas(c))
                .collect(),
            ..Self::default()
        }
    }
    fn renderer(&self, key: &str) -> Result<Arc<HostFeed>, &'static str> {
        let asset = self.asset.as_ref().ok_or("本场未绑定虚拟形象")?;
        if asset.content_digest().ok() != Some(key) {
            return Err("场景与本场角色版本不同");
        }
        let mut slot = self.feed.lock().unwrap();
        if let Some(feed) = slot.upgrade() {
            return Ok(feed);
        }
        let feed = Arc::new(
            HostFeed::open(asset.clone(), self.profile.resolution.short_edge() * 8 / 9)
                .map_err(|_| "无法启动角色渲染进程")?,
        );
        *slot = Arc::downgrade(&feed);
        Ok(feed)
    }
    pub fn with_host<T>(
        &self,
        version: u64,
        pid: u32,
        submit: impl FnOnce() -> Result<T, &'static str>,
    ) -> Result<T, &'static str> {
        let s = self.state.lock().unwrap();
        if s.version != version
            || !s.host_present
            || s.host_pid != Some(pid)
            || s.pending.is_some()
            || s.applying.is_some()
            || s.active.is_none()
        {
            return Err("scene changed");
        }
        submit()
    }
    pub fn gesture_visit(&self) -> Option<u64> {
        let s = self.state.lock().unwrap();
        if s.pending.is_some() || s.playlist.stopping() {
            return None;
        }
        // Pose selection precedes publication. A zero-offset opening or
        // cut cue must use the incoming visit on its very first frame.
        let (scene, version) = if let Some(next) = &s.applying {
            (&next.scene, s.version.checked_add(1)?)
        } else if let Some((scene, _)) = &s.active {
            (scene, s.version)
        } else {
            return Some(s.version);
        };
        self.canvases
            .iter()
            .any(|&canvas| scene.shows_host(canvas))
            .then_some(version)
    }
    pub fn host_ready(&self) -> bool {
        let s = self.state.lock().unwrap();
        s.host_pid.is_some() && s.pending.is_none() && s.applying.is_none() && s.active.is_some()
    }
    pub fn transport(
        &self,
        version: u64,
        revision: u64,
        layer: u32,
        cmd: Transport,
    ) -> Result<u64, &'static str> {
        let mut state = self.state.lock().unwrap();
        if state.version != version
            || state.playlist.stopping()
            || state.pending.is_some()
            || state.applying.is_some()
            || state.command.is_some()
            || state.cue.pending()
            || state.media_revision != revision
            || !state.media.iter().any(|p| p.layer == layer)
        {
            return Err("media changed");
        }
        if matches!(cmd,Transport::Volume{fader} if fader.percent>150) {
            return Err("invalid levels");
        }
        state.media_revision = state.media_revision.checked_add(1).ok_or("media changed")?;
        state.command = Some((layer, cmd));
        Ok(state.media_revision)
    }
    // Do not hold the frame lock while verifying files, decoding or drawing text.
    // A duplicate request stays idempotent even if its files have since disappeared.
    fn check(
        state: &State,
        expected: u64,
        scene: &Scene,
        transition: Transition,
        mix_recall: Option<MixRecall>,
    ) -> Result<Option<u64>, &'static str> {
        if state.levels.pending() {
            return Err("layer mix changed");
        }
        if state.slides.pending() {
            return Err("slideshow changed");
        }
        if state.texts.pending() {
            return Err("scene text changed");
        }
        if state.timers.pending() {
            return Err("scene timer changed");
        }
        if state.playlist.busy() {
            return Err("playlist active");
        }
        if state.automation.active() {
            return Err("automatic take active");
        }
        let Some((active, _)) = &state.active else {
            return Err("scene not ready");
        };
        if expected != state.version {
            if expected.checked_add(1) == Some(state.version)
                && active == scene
                && state.last_mix_recall == mix_recall
                && state.last_transition == transition
            {
                return Ok(Some(state.version));
            }
            return Err("scene changed");
        }
        let next = expected.checked_add(1).ok_or("scene sequence exhausted")?;
        if let Some((other, effect, mix)) = state
            .pending
            .as_ref()
            .map(|p| (&p.scene, p.transition, p.mix_recall))
            .or_else(|| {
                state
                    .applying
                    .as_ref()
                    .map(|a| (&a.scene, a.transition, a.mix_recall))
            })
        {
            return if other == scene && effect == transition && mix == mix_recall {
                Ok(Some(next))
            } else {
                Err("scene change pending")
            };
        }
        Ok(None)
    }
    pub fn prepare(
        &self,
        expected: u64,
        scene: Scene,
        transition: Transition,
    ) -> Result<Stage, &'static str> {
        transition.validate()?;
        if let Some(version) = Self::check(
            &self.state.lock().unwrap(),
            expected,
            &scene,
            transition,
            None,
        )? {
            return Ok(Stage::AlreadyAccepted(version));
        }
        let _guard = self
            .preparing
            .try_lock()
            .map_err(|_| "scene change pending")?;
        let mut prepared = Prepared::new(scene, Some(self))?;
        prepared.transition = transition;
        Ok(Stage::Ready(Box::new(prepared)))
    }
    pub fn enqueue(&self, expected: u64, prepared: Stage) -> Result<u64, &'static str> {
        let prepared = match prepared {
            Stage::Ready(value) => *value,
            Stage::AlreadyAccepted(version) => return Ok(version),
        };
        let mut state = self.state.lock().unwrap();
        if let Some(version) = Self::check(
            &state,
            expected,
            &prepared.scene,
            prepared.transition,
            prepared.mix_recall,
        )? {
            return Ok(version);
        }
        let old = state.preload.take();
        state.pending = Some(prepared);
        state.mix_take_failed = false;
        state.take_failed = false;
        drop(state);
        drop(old);
        Ok(expected + 1)
    }
    pub fn request(
        &self,
        expected: u64,
        scene: Scene,
        transition: Transition,
    ) -> Result<u64, &'static str> {
        self.enqueue(expected, self.prepare(expected, scene, transition)?)
    }
    pub fn begin_frame(&self, sample: u64) -> Option<Prepared> {
        self.begin_frame_with(sample, |_| false)
    }

    pub fn begin_frame_with(
        &self,
        sample: u64,
        recall: impl FnOnce(MixRecall) -> bool,
    ) -> Option<Prepared> {
        let mut state = self.state.lock().unwrap();
        if state.command.is_some() {
            return None;
        }
        let next = state.pending.take()?;
        state.mix_take_failed = false;
        if !next.players.ready()
            || !next.inputs.sample_for(&next.scene).issues.is_empty()
            || next
                .host
                .as_ref()
                .is_some_and(|feed| feed.latest().is_err())
        {
            state.take_failed = true;
            self.auto_result(&mut state, Phase::Failed, sample);
            self.end_playlist(&mut state, orange_program::scene::playlist::Phase::Failed);
            return None;
        }
        // This is the last fallible step. No scene or audio state changes
        // before both sides are ready for this exact programme sample.
        if next.mix_recall.is_some_and(|edit| !recall(edit)) {
            state.take_failed = true;
            state.mix_take_failed = true;
            self.auto_result(&mut state, Phase::MixChanged, sample);
            return None;
        }
        state
            .playlist
            .clear_cue("take", sample, self.reporter.as_ref());
        state.applying = Some(Applying {
            mix_recall: next.mix_recall,
            scene: next.scene.clone(),
            transition: next.transition,
            start: sample,
            elapsed: 0,
        });
        state.command = None;
        state.media_revision = 0;
        Some(next)
    }
    pub fn published(&self, scene: &Scene, sample: u64) -> Option<u64> {
        let mut state = self.state.lock().unwrap();
        if let Some(next) = &mut state.applying {
            next.elapsed = sample - next.start;
            if next.elapsed < next.transition.samples() {
                return None;
            }
            let next = state.applying.take().unwrap();
            let version = state.version;
            state.version += 1;
            self.auto_result(&mut state, Phase::Applied, sample);
            state.last_mix_recall = next.mix_recall;
            state.last_transition = next.transition;
            state.texts = Default::default();
            state.levels = Default::default();
            state.cue.new_visit();
            state.slides.begin(&next.scene);
            state.timers.begin(&next.scene);
            state.scene_start = next.start;
            if let Some((old, from)) = state.active.replace((next.scene, sample)) {
                state.recent.leave(&old, version, from, scene.id);
            }
            self.playlist_applied(&mut state, sample);
        } else if state.active.is_none() {
            state.slides.begin(scene);
            state.timers.begin(scene);
            state.scene_start = sample;
            state.active = Some((scene.clone(), sample));
        } else {
            return None;
        }
        Some(state.version)
    }
    pub fn can_resume(&self, version: Option<u64>) -> bool {
        let s = self.state.lock().unwrap();
        s.active.is_some()
            && Some(s.version) == version
            && s.pending.is_none()
            && s.applying.is_none()
    }
    #[cfg(test)]
    fn status(&self) -> Value {
        self.snapshot(true)
    }
    /// Read only the public timeline, without building a local editor
    /// snapshot or copying layer names, masks, device details or file paths.
    pub(crate) fn overview(&self) -> Option<crate::room_monitor::Scene> {
        let state = self.state.lock().unwrap();
        let (active, at) = state.active.as_ref()?;
        let cover = state.curtain.status();
        let cue = state.cue.status.last.as_ref().map(|e| e.sample_48k);
        Some(crate::room_monitor::Scene {
            id: u64::from(active.id),
            version: state.version,
            pending: state.pending.is_some() || state.applying.is_some(),
            mask_pending: cover.pending,
            minimum_sample: (*at)
                .max(state.levels.picture_floor())
                .max(cover.sample_48k.unwrap_or_default())
                .max(cue.unwrap_or_default()),
        })
    }

    pub fn snapshot(&self, local: bool) -> Value {
        let state = self.state.lock().unwrap();
        let Some((active, sample)) = &state.active else {
            return Value::Null;
        };
        let transition=state.applying.as_ref().map(|a|json!({
            "target":a.scene.name,"effect":a.transition.effect,"duration_ms":a.transition.duration_ms,
            "start_sample_48k":a.start,"elapsed_ms":a.elapsed/48
        }));
        let sources = active
            .layers
            .iter()
            .chain(state.applying.iter().flat_map(|a| a.scene.layers.iter()))
            .filter_map(|l| {
                if let Input::Capture {
                    source,
                    standby_on_loss,
                    ..
                } = &l.input
                    && l.needs_capture()
                {
                    let mut item = json!({"layer":l.id,"kind":source});
                    if *standby_on_loss {
                        item["standby_on_loss"] = true.into();
                    }
                    if let Some(size) = l.capture_size {
                        item["capture_size"] = json!(size);
                    }
                    Some(item)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        let mut automatic = state.automation.status();
        let mut playlist = state.playlist.status(state.automation.clock);
        let (countdowns, timers) = state.timer_status(&mut automatic, &mut playlist);
        let slideshows = state.slide_status(active, &mut automatic, &mut playlist);
        let mut out = json!({"id":active.id,"name":active.name,"version":state.version,"capture_sources":sources,
            "countdowns":countdowns,"timers":timers,"texts":state.texts.status(active),
            "slideshows":slideshows,
            "layer_mix":self.layer_status(&state,active),
            "media_cue":state.cue.status,
            "cue_layers":active.layers.iter().filter(|l|!l.locked && matches!(l.input,Input::Media{..})).map(|l|l.id).collect::<Vec<_>>(),
            "host_present":state.host_present,"renderer_pid":state.host_pid,"host_sample_48k":state.host_sample,
            "automatic":automatic,"playlist":playlist,"playlist_finish":true,"card_sync":state.playlist.sync_status(),"media":state.media,"media_sample":state.media_sample,"media_revision":state.media_revision,"media_pending":state.command.is_some() || state.cue.pending(),
            "capture_health":state.capture_readings,"capture_delays":state.delays,"capture_instances":state.instances,"capture_issues":state.issues,"take_failed":state.take_failed,"preload":state.preload.as_ref().map(preload::Slot::status),
            "sample_48k":sample,"transition":transition,"pending":state.pending.is_some() || state.applying.is_some()});
        if local {
            out["mix_take"] = json!({
                "failed":state.mix_take_failed && state.take_failed,
                "slot":state.last_mix_recall.map(|e| e.slot),
                "start_sample_48k":state.scene_start,
            });
            out["output_masks"] =
                json!({"version":1,"canvases":self.canvases,"masks":state.curtain.masks.as_ref()});
            out["capture_holds"] = json!(state.curtain.hold_views());
            out["capture_cover"] = json!(state.curtain.status());
            out["recent"] = json!(state.recent.visits());
            out["placement"] = json!(self.placement_status(&state, active));
            out["layout_memory"] = json!(Self::layout_memories(&state));
            out["placement_levels"] =
                json!({"version":1,"undo_levels":Self::placement_undo_levels(&state)});
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transition_reserves_one_version_and_commits_after_the_last_frame() {
        let a = Scene::new(1, "A".into());
        let b = Scene::new(2, "B".into());
        let s = Switcher::default();
        s.published(&a, 0);
        let spec = Transition {
            effect: orange_program::scene::transition::Effect::Dissolve,
            duration_ms: 600,
        };
        let mut air = OnAir::new(Prepared::new(a.clone(), Some(&s)).unwrap());
        assert!(
            s.request(
                0,
                b.clone(),
                Transition {
                    duration_ms: 111,
                    ..spec
                }
            )
            .is_err()
        );
        assert_eq!(s.request(0, b.clone(), spec), Ok(1));
        for step in 0..=15 {
            let t = (step + 1) * 1920;
            assert!(air.advance(Some(&s), t, &mut [[0; SAMPLES]; 3], 0));
            assert_eq!(s.request(0, b.clone(), spec), Ok(1));
            assert!(s.request(0, b.clone(), Transition::default()).is_err());
            assert!(s.request(0, a.clone(), spec).is_err());
            assert_eq!(
                s.published(&air.current.scene, t),
                (step == 15).then_some(1)
            );
            if step < 15 {
                let status = s.status();
                assert_eq!(status["transition"]["elapsed_ms"], step * 40);
                assert_eq!(status["pending"], true);
                assert_eq!(status["name"], "A");
                assert_eq!(status["recent"], json!([]));
            }
        }
        assert!(air.outgoing.is_none());
        assert_eq!(s.status()["sample_48k"], 30720);
        assert_eq!(s.status()["name"], "B");
        assert!(s.snapshot(false).get("recent").is_none());
        let recent: Vec<orange_program::scene::recall::Visit> =
            serde_json::from_value(s.status()["recent"].clone()).unwrap();
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].version, 0);
        assert!(recent[0].matches(&a));
        assert_eq!(s.request(0, b.clone(), spec), Ok(1));
        assert_eq!(s.request(0, b, Transition::default()), Err("scene changed"));
    }
    #[test]
    fn repeated_or_stale_takes_do_not_change_the_committed_frame() {
        let a = Scene::new(1, "A".into());
        let b = Scene::new(2, "B".into());
        let cuts = Switcher::default();
        let cut = Transition::default();
        assert!(cuts.request(0, b.clone(), cut).is_err());
        assert_eq!(cuts.published(&a, 0), Some(0));
        assert_eq!(cuts.request(0, b.clone(), cut), Ok(1));
        assert_eq!(cuts.request(0, b.clone(), cut), Ok(1));
        assert!(cuts.request(0, a.clone(), cut).is_err());
        let next = cuts.begin_frame(1920).unwrap();
        assert_eq!(cuts.status()["name"], "A");
        assert_eq!(cuts.request(0, b.clone(), cut), Ok(1));
        assert_eq!(cuts.published(&next.scene, 1920), Some(1));
        assert_eq!(cuts.published(&next.scene, 3840), None);
        assert_eq!(cuts.request(0, b, cut), Ok(1));
        assert!(cuts.request(0, a, cut).is_err());
        assert!(cuts.begin_frame(3840).is_none());
        assert_eq!(cuts.status()["sample_48k"], 1920);
        assert_eq!(cuts.status()["version"], 1);
    }
}
