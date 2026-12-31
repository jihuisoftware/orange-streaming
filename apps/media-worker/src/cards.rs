//! Live cards belong to a local scene programme. Text is consumed
//! on the preparation thread. Only bounded raster images and PCM reach the clock.
mod readings;
use readings::Readings;
mod rotation;
use crate::{Room, monitor};
use orange_program::scene::card::deck::{Deck, Edit};
use orange_program::{
    canvas::Canvas,
    scene::card::{
        Graphic, Origin, Spec,
        poll::{Board, Summary},
        ticker::Ticker,
    },
    video::Resolution,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, &'static str>;
const LEASE: Duration = Duration::from_secs(3);
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Show {
    pub id: String,
    pub expected: u64,
    pub gate: u64,
    pub scene: u64,
    issued_ms: u64,
    pub origin: Option<Origin>,
    #[serde(default)]
    keyword_reply: bool,
    keyword_gesture: Option<orange_program::gesture::Edit>,
    #[serde(default)]
    read_aloud: Vec<usize>,
    spec: Content,
}

// Preserve the original single-card wire format. A deck is never a
// moderation lease and cannot carry a viewer identity.
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Content {
    One(Spec),
    Reply { reply: Spec },
    Scroll { ticker: Ticker },
    Rotation(Deck),
    Poll(Board),
}
impl Content {
    fn validate(&self, origin: Option<Origin>) -> Result<()> {
        match self {
            Self::One(spec) => spec.validate(origin),
            Self::Reply { reply } => reply.validate_reply(origin),
            Self::Scroll { ticker } => ticker.validate(origin),
            Self::Rotation(d) if origin.is_none() => d.validate(),
            Self::Poll(board) if origin.is_none() => board.graphic().map(|_| ()),
            Self::Poll(_) | Self::Rotation(_) => Err("live comments cannot be scheduled"),
        }
    }
}
struct Rotation {
    // The deck identity survives slide changes so other cards can be
    // reviewed while it runs. Transport buttons address one exact step.
    revision: u64,
    clock: rotation::Clock,
    slides: Vec<Arc<Images>>,
}
pub(crate) struct Images {
    wide: Graphic,
    tall: Graphic,
    pub(crate) duration: Option<u64>,
}
impl Images {
    pub(crate) fn ticker_direction(&self) -> Option<orange_program::scene::ticker::Direction> {
        self.wide.ticker_direction()
    }
}
pub struct Frame {
    pub(crate) reaction: Option<crate::gestures::Reaction>,
    pub(crate) images: Arc<Images>,
    pub(crate) elapsed: u64,
    pub(crate) duration: Option<u64>,
}
impl Frame {
    pub fn paint(&self, canvas: Canvas, rgba: &mut [u8]) {
        self.graphic(canvas)
            .paint(rgba, self.elapsed, self.duration);
    }
    pub(crate) fn graphic(&self, canvas: Canvas) -> &Graphic {
        match canvas {
            Canvas::Landscape => &self.images.wide,
            Canvas::Portrait => &self.images.tall,
        }
    }
}
struct Poll {
    summary: Summary,
    sources: Vec<Origin>,
}

struct Active {
    poll: Option<Poll>,
    keyword_reply: bool,
    keyword_gesture: Option<orange_program::gesture::Edit>,
    reply: bool,
    id: String,
    origin: Option<Origin>,
    gate: u64,
    scene: u64,
    renewed: Instant,
    start: Option<u64>,
    images: Arc<Images>,
    readings: Readings,
    rotation: Option<Rotation>,
}

impl Active {
    fn reads_current(&self) -> bool {
        let index = self.rotation.as_ref().map_or(0, |r| {
            r.clock.cursor().map_or(r.slides.len() - 1, |cur| cur.index)
        });
        self.readings.selected(index)
    }

    fn leased(&self) -> bool {
        self.origin.is_some()
            || self
                .poll
                .as_ref()
                .is_some_and(|p| p.summary.counts.is_none())
    }
    fn online(&self, controller: &Controller) -> bool {
        self.origin.is_none_or(|o| controller.sending(o))
            && self
                .poll
                .as_ref()
                .is_none_or(|p| p.sources.iter().copied().all(|o| controller.sending(o)))
    }
}

#[derive(Default)]
struct State {
    revision: u64,
    current: Option<Active>,
    sample: u64,
    last: Option<&'static str>,
}
impl State {
    fn event(&self, action: &str) {
        if let Some(card) = &self.current {
            let item = card.rotation.as_ref().map(|r| {
                let (index, round) = r
                    .clock
                    .cursor()
                    .map_or((r.slides.len(), u64::from(r.clock.rounds)), |c| {
                        (c.index + 1, c.round)
                    });
                json!({"index":index,"total":r.slides.len(),"round":round})
            });
            monitor::report(
                json!({"card_event":{"item":item,"action":action,"revision":self.revision,
                "sample_48k":self.sample,"read_aloud":card.reads_current(),"origin":card.origin,"reply":card.reply,"keyword_reply":card.keyword_reply,"ticker":card.images.ticker_direction(),"poll":card.poll.as_ref().map(|p|&p.summary),"seconds":card.images.duration.map(|v|v/48000).unwrap_or(0)}}),
            );
        }
    }
    fn remove(&mut self, why: &'static str) {
        self.event(why);
        self.last = Some(why);
        self.current = None;
        self.revision += 1;
    }
}

pub struct Controller {
    pub(crate) practice: crate::rehearsal::Gate,
    // The same wire slots identify output-N in Windows rooms and
    // target-N in the independent studio. Never probe both namespaces.
    room_outputs: bool,
    state: Mutex<State>,
    created: Instant,
    preparation: Arc<tokio::sync::Semaphore>,
}
impl Default for Controller {
    fn default() -> Self {
        Self {
            practice: Default::default(),
            room_outputs: false,
            state: Default::default(),
            created: Instant::now(),
            preparation: Arc::new(tokio::sync::Semaphore::new(1)),
        }
    }
}
impl Controller {
    pub(crate) fn for_local_session(independent: bool) -> Self {
        Self {
            room_outputs: !independent,
            ..Default::default()
        }
    }
    fn destination(&self, origin: Origin) -> String {
        if self.room_outputs {
            format!("output-{}", origin.target)
        } else {
            origin.destination()
        }
    }
    // A room can keep streaming after the desk closes. Its manual cards
    // and published results must also expire if the desk disappears.
    fn needs_renewal(&self, card: &Active) -> bool {
        self.room_outputs || card.leased()
    }
    fn fresh(&self, issued_ms: u64) -> bool {
        (self.created.elapsed().as_millis() as u64)
            .checked_sub(issued_ms)
            .is_some_and(|ms| ms <= 3000)
    }
    pub fn snapshot(&self) -> Value {
        let s = self.state.lock().unwrap();
        let mut value = json!({"revision":s.revision,"now_ms":self.created.elapsed().as_millis() as u64,"last":s.last});
        value["room_lease"] = self.room_outputs.into();
        value["deck_version"] = json!(1);
        value["poll_version"] = json!(1);
        value["read_aloud_version"] = json!(1);
        value["deck_tickers"] = json!(true);
        value["ticker_version"] = json!(1);
        value["keyword_version"] = json!(1);
        value["keyword_gesture_version"] = json!(1);
        value["reply_version"] = json!(1);
        value["poll_continuations"] = json!(true);
        if let Some(c) = &s.current {
            value["id"] = json!(c.id);
            let gap = c
                .rotation
                .as_ref()
                .and_then(|r| r.clock.cursor())
                .is_some_and(|cur| cur.gap);
            if !gap {
                if let Some(direction) = c.images.ticker_direction() {
                    value["ticker"] = json!(direction);
                }
                if c.reads_current() {
                    value["read_aloud"] = true.into();
                }
            }
            value["origin"] = json!(c.origin);
            if c.keyword_reply {
                value["keyword_reply"] = true.into();
            }
            if c.reply {
                value["reply"] = true.into();
            }
            if let Some(poll) = &c.poll {
                value["poll"] = json!(poll.summary);
            }
            value["start_sample_48k"] = json!(c.start);
            if let Some(r) = &c.rotation
                && let Some(cur) = r.clock.cursor()
            {
                value["rotation"] = json!({"revision":r.revision,"index":cur.index+1,"total":r.slides.len(),"round":cur.round,
                    "rounds":r.clock.rounds,"paused":r.clock.paused,"gap":cur.gap,"pending":r.clock.pending.is_some()});
                value["remaining_ms"] = json!(cur.remaining.div_ceil(48));
            } else {
                value["remaining_ms"] = json!(c.images.duration.map(|n| {
                    n.saturating_sub(s.sample.saturating_sub(c.start.unwrap_or(s.sample)))
                        .div_ceil(48)
                }));
            }
        }
        value
    }

    pub async fn show(
        room: &Room,
        edit: Show,
        stop: &tokio::sync::watch::Sender<bool>,
    ) -> Result<u64> {
        let controller = room.cards.as_ref().ok_or("card unavailable")?;
        if edit.id.len() != 32
            || !edit.id.bytes().all(|c| c.is_ascii_hexdigit())
            || !controller.fresh(edit.issued_ms)
            || stop.is_closed()
            || *stop.borrow()
        {
            return Err("card changed");
        }
        edit.spec
            .validate(edit.origin)
            .map_err(|_| "invalid card")?;
        let eligible = |origin: Origin| {
            room.config
                .destinations
                .iter()
                .any(|d| d.id == controller.destination(origin) && d.platform.studio_comments())
        };
        if edit.origin.is_some_and(|o| {
            if o.practice() {
                !room.config.destinations.is_empty() || !controller.practice.accepts(o.connection)
            } else {
                !eligible(o)
            }
        }) {
            return Err("card source changed");
        }
        let reply = matches!(
            &edit.spec,
            Content::Reply { .. }
                | Content::Scroll {
                    ticker: Ticker { reply: true, .. }
                }
        );
        // Automatic replies can only fill a vacant slot. The regular
        // source, content and speech checks also apply to this operation.
        if edit.keyword_reply && (!reply || edit.origin.is_none() || controller.occupied()) {
            return Err("card unavailable");
        }
        if let Some(gesture) = edit.keyword_gesture
            && (!edit.keyword_reply || gesture.action == orange_program::gesture::Action::Stop)
        {
            return Err("invalid keyword gesture");
        }
        let poll = if let Content::Poll(board) = &edit.spec {
            if board.sources.is_empty() != room.config.destinations.is_empty()
                || !board.sources.iter().copied().all(eligible)
            {
                return Err("card source changed");
            }
            Some(Poll {
                summary: board.summary(),
                sources: board.sources.clone(),
            })
        } else {
            None
        };
        let plan = edit.script(room.config.host().is_some())?;
        let delay_ms = if plan.is_empty() {
            0
        } else {
            room.mixer.presenter_delay_ms()
        };
        let created = controller.created;
        let stop_signal = stop.clone();
        let resolution = room.config.video.resolution;
        // One bounded preparation per room, even after a control timeout.
        let permit = controller
            .preparation
            .clone()
            .try_acquire_owned()
            .map_err(|_| "card unavailable")?;
        let (images, rotation, readings) = tokio::task::spawn_blocking(move || -> Result<_> {
            let _permit = permit;
            let readings = Readings::prepare(&plan, delay_ms, || {
                stop_signal.is_closed()
                    || *stop_signal.borrow()
                    || created.elapsed().as_millis() > u128::from(edit.issued_ms) + 3000
            })?;
            let prepared: Result<_> = match edit.spec {
                Content::One(spec) | Content::Reply { reply: spec } => {
                    Ok((Arc::new(Self::prepare(&spec, resolution)?), None))
                }
                Content::Scroll { ticker } => {
                    let build = |canvas| {
                        Graphic::build_ticker(&ticker.spec, ticker.direction, canvas, resolution)
                            .map_err(|_| "invalid card")
                    };
                    Ok((
                        Arc::new(Images {
                            wide: build(Canvas::Landscape)?,
                            tall: build(Canvas::Portrait)?,
                            duration: ticker.spec.duration(),
                        }),
                        None,
                    ))
                }
                Content::Poll(board) => Ok((
                    Arc::new(Self::prepare(&board.graphic()?, resolution)?),
                    None,
                )),
                Content::Rotation(deck) => {
                    let slides = deck
                        .cards
                        .iter()
                        .map(|card| Self::prepare(card, resolution).map(Arc::new))
                        .collect::<Result<Vec<_>>>()?;
                    Ok((
                        slides[0].clone(),
                        Some(Rotation {
                            revision: 0,
                            clock: rotation::Clock::new(&deck),
                            slides,
                        }),
                    ))
                }
            };
            let (images, rotation) = prepared?;
            Ok((images, rotation, readings))
        })
        .await
        .map_err(|_| "card unavailable")??;
        // Font loading takes no live-state locks. Check the original approval
        // against the actual programme again after preparing both images.
        let gate = room.standby.permit()?;
        if gate.revision() != edit.gate
            || *stop.borrow()
            || !room.scenes.as_ref().is_some_and(|s| {
                if edit.keyword_reply {
                    s.keyword_ready(edit.scene)
                } else {
                    s.can_resume(Some(edit.scene))
                }
            })
        {
            return Err("card changed");
        }
        if edit.origin.is_some_and(|o| !controller.sending(o))
            || poll
                .as_ref()
                .is_some_and(|p| !p.sources.iter().copied().all(|o| controller.sending(o)))
        {
            return Err("card source changed");
        }
        let mut s = controller.state.lock().unwrap();
        if s.revision != edit.expected
            || !controller.fresh(edit.issued_ms)
            || (edit.keyword_reply && s.current.is_some())
            || s.current.as_ref().is_some_and(|c| c.id == edit.id)
        {
            return Err("card changed");
        }
        s.event("replaced");
        s.revision += 1;
        s.last = None;
        s.current = Some(Active {
            poll,
            reply,
            keyword_reply: edit.keyword_reply,
            keyword_gesture: edit.keyword_gesture,
            id: edit.id,
            origin: edit.origin,
            scene: edit.scene,
            gate: edit.gate,
            start: None,
            renewed: controller.created + Duration::from_millis(edit.issued_ms),
            images,
            rotation,
            readings,
        });
        Ok(s.revision)
    }
    pub(crate) fn occupied(&self) -> bool {
        self.state.lock().unwrap().current.is_some()
    }
    pub(crate) async fn playlist_images(
        &self,
        specs: Vec<Spec>,
        resolution: Resolution,
    ) -> Result<Vec<Arc<Images>>> {
        if specs.len() > orange_program::scene::card::deck::MAX_CARDS {
            return Err("invalid playlist card");
        }
        let permit = self
            .preparation
            .clone()
            .try_acquire_owned()
            .map_err(|_| "card unavailable")?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            specs
                .iter()
                .map(|spec| Self::prepare(spec, resolution).map(Arc::new))
                .collect()
        })
        .await
        .map_err(|_| "card unavailable")?
    }
    fn prepare(spec: &Spec, resolution: Resolution) -> Result<Images> {
        let build = |canvas| Graphic::build(spec, canvas, resolution).map_err(|_| "invalid card");
        Ok(Images {
            wide: build(Canvas::Landscape)?,
            tall: build(Canvas::Portrait)?,
            duration: spec.duration(),
        })
    }
    fn sending(&self, o: Origin) -> bool {
        if o.practice() {
            self.practice.accepts(o.connection)
        } else {
            monitor::connection_is_sending(&self.destination(o), o.connection)
        }
    }
    pub fn update(&self, id: &str, renew: Option<u64>) -> bool {
        let mut s = self.state.lock().unwrap();
        let Some(c) = s.current.as_mut().filter(|c| c.id == id) else {
            return false;
        };
        if let Some(issued) = renew {
            if !self.needs_renewal(c) || !self.fresh(issued) || c.renewed.elapsed() >= LEASE {
                return false;
            }
            // A delayed or replayed heartbeat must not buy another lease.
            let observed = self.created + Duration::from_millis(issued);
            if observed <= c.renewed {
                return false;
            }
            c.renewed = observed;
        } else {
            s.remove("hidden");
        }
        true
    }
    pub fn edit(&self, id: &str, expected: u64, op: Edit) -> bool {
        let mut state = self.state.lock().unwrap();
        state
            .current
            .as_mut()
            .filter(|c| c.id == id)
            .and_then(|c| c.rotation.as_mut())
            .is_some_and(|r| r.revision == expected && r.clock.request(op))
    }
    // Only an empty slot may carry a pending route approval across this
    // revision. Return the exact pair from inside the same critical section.
    pub fn detach(&self) -> Option<(u64, u64)> {
        let mut s = self.state.lock().unwrap();
        let prior = s.revision;
        let empty = s.current.is_none();
        // Invalidate even a show request still being rasterized.
        s.remove("detached");
        empty.then_some((prior, s.revision))
    }
    pub fn frame(
        &self,
        room: &Room,
        sample: u64,
        standby: crate::standby::Frame,
        pcm: &mut [i16],
    ) -> Option<Frame> {
        // Read the scene before taking the card lock. A take in progress can
        // carry an already visible card, but cannot admit a new approval.
        let initial = {
            let s = self.state.lock().unwrap();
            let c = s.current.as_ref()?;
            (c.start.is_none() || c.keyword_reply).then_some((s.revision, c.scene, c.keyword_reply))
        };
        let ready = initial.is_none_or(|(_, scene, keyword)| {
            room.scenes.as_ref().is_some_and(|s| {
                if keyword {
                    s.keyword_ready(scene)
                } else {
                    s.can_resume(Some(scene))
                }
            })
        });
        let mut s = self.state.lock().unwrap();
        s.sample = sample;
        let card = s.current.as_ref()?;
        if card.start.is_none() && initial.map(|x| x.0) != Some(s.revision) {
            return None;
        }
        let elapsed = sample.saturating_sub(card.start.unwrap_or(sample));
        let reason = if standby.active || standby.revision() != card.gate {
            Some("covered")
        } else if !ready {
            Some("scene_changed")
        } else if self.needs_renewal(card) && card.renewed.elapsed() >= LEASE {
            Some("controller_lost")
        } else if !card.online(self) {
            Some("source_lost")
        } else if card.rotation.is_none() && card.images.duration.is_some_and(|n| elapsed >= n) {
            Some("expired")
        } else {
            None
        };
        if let Some(why) = reason {
            s.remove(why);
            return None;
        }
        let first = card.start.is_none();
        let c = s.current.as_mut()?;
        if first {
            c.start = Some(sample);
        }
        let mut at = elapsed;
        let mut in_gap = false;
        let mut action = first.then_some("shown");
        if let Some(r) = &mut c.rotation {
            action = r.clock.tick(sample);
            let Some(cur) = r.clock.cursor() else {
                s.remove("complete");
                return None;
            };
            if action.is_some() {
                r.revision += 1;
                c.images = r.slides[cur.index].clone();
            }
            // Keep moving glyphs exactly where the operator paused.
            at = if c.images.ticker_direction().is_some() {
                cur.elapsed
            } else {
                r.clock.paint_elapsed(&cur)
            };
            in_gap = cur.gap;
            if !cur.gap && !r.clock.paused && action != Some("resumed") {
                c.readings.mix(cur.index, cur.elapsed, pcm);
            }
        } else {
            c.readings.mix(0, elapsed, pcm);
        }
        let reaction = c.keyword_gesture.map(|edit| crate::gestures::Reaction {
            edit,
            start: sample - elapsed,
        });
        let images = Arc::clone(&c.images);
        if let Some(what) = action {
            s.event(what);
        }
        (!in_gap).then_some(Frame {
            reaction,
            duration: images.duration,
            images,
            elapsed: at,
        })
    }
}

#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;
    #[test]
    fn live_ticker_refuses_unbounded_or_ambiguous_approvals() {
        let mut spec = Spec {
            title: "观众提问".into(),
            text: "How long?".into(),
            seconds: 7,
            ..Default::default()
        };
        let origin = Some(Origin {
            target: 2,
            connection: 4,
        });
        let parse = |s: &Spec, reply| {
            serde_json::from_value::<Content>(
                json!({"ticker":{"spec":s,"direction":"right","reply":reply}}),
            )
            .unwrap()
        };
        assert!(parse(&spec, false).validate(origin).is_ok());
        assert!(parse(&spec, true).validate(origin).is_err());
        spec.title = "主播回复".into();
        assert!(parse(&spec, true).validate(origin).is_ok());
        assert!(parse(&spec, true).validate(None).is_err());
        spec.seconds = 0;
        assert!(parse(&spec, false).validate(None).is_err());
        spec.seconds = 31;
        assert!(parse(&spec, true).validate(origin).is_err());
        assert!(
            serde_json::from_value::<Content>(
                json!({"ticker":{"spec":spec,"direction":"left","reply":false,"author":"private"}})
            )
            .is_err()
        );
    }

    #[test]
    fn screen_reply_requires_an_explicit_operation_and_origin() {
        let spec = Spec {
            text: "test".into(),
            title: "主播回复".into(),
            ..Default::default()
        };
        let origin = Some(Origin {
            target: 1,
            connection: 7,
        });
        let message = serde_json::from_value::<Content>(json!({"reply":spec})).unwrap();
        assert!(message.validate(origin).is_ok());
        assert!(message.validate(None).is_err());
        assert!(
            message
                .validate(Some(Origin {
                    target: 0,
                    connection: 7
                }))
                .is_err()
        );
        assert!(Content::One(spec.clone()).validate(origin).is_err());
        assert!(
            serde_json::from_value::<Content>(json!({"reply":spec,"author":"private"})).is_err()
        );
    }
    #[test]
    fn room_cards_resolve_the_exact_destination_namespace() {
        let slot = Origin {
            target: 2,
            connection: 5,
        };
        assert_eq!(
            Controller::for_local_session(true).destination(slot),
            "target-2"
        );
        assert_eq!(
            Controller::for_local_session(false).destination(slot),
            "output-2"
        );
    }
    #[test]
    fn duplicate_heartbeats_and_expired_comments_cannot_extend_a_lease() {
        let images = Controller::prepare(
            &Spec {
                text: "temporary".into(),
                ..Default::default()
            },
            Resolution::P540,
        )
        .unwrap();
        let start = Instant::now() - Duration::from_secs(10);
        let controller = Controller {
            practice: Default::default(),
            room_outputs: false,
            created: start,
            preparation: Arc::new(tokio::sync::Semaphore::new(1)),
            state: Mutex::new(State {
                revision: 1,
                current: Some(Active {
                    poll: None,
                    reply: false,
                    keyword_reply: false,
                    keyword_gesture: None,
                    id: "first".into(),
                    origin: Some(Origin {
                        target: 1,
                        connection: 5,
                    }),
                    gate: 0,
                    scene: 1,
                    renewed: start + Duration::from_secs(9),
                    start: Some(48_000),
                    images: Arc::new(images),
                    readings: Readings::default(),
                    rotation: None,
                }),
                ..Default::default()
            }),
        };
        assert!(!controller.update("first", Some(10001 + 60000)));
        assert!(!controller.update("first", Some(500)));
        assert!(!controller.update("other", None));
        assert!(controller.update("first", Some(9500)));
        assert!(!controller.update("first", Some(9500)));
        assert!(!controller.update("first", Some(9400)));
        controller
            .state
            .lock()
            .unwrap()
            .current
            .as_mut()
            .unwrap()
            .renewed = start;
        assert!(!controller.update("first", Some(9900)));
        let s = controller.snapshot();
        assert!(!s.to_string().contains("temporary"));
        assert_eq!(s["origin"]["target"], 1);
    }
}
