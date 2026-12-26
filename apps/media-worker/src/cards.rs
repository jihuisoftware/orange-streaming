//! Live cards belong to the independent scene programme. Text is consumed
//! on the preparation thread. Only bounded raster images reach the clock.
use crate::{Room, monitor};
use orange_program::{
    canvas::Canvas,
    scene::card::{Graphic, Origin, Spec},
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
    pub spec: Spec,
}
struct Images {
    wide: Graphic,
    tall: Graphic,
    duration: Option<u64>,
}
pub struct Frame {
    images: Arc<Images>,
    elapsed: u64,
}
impl Frame {
    pub fn paint(&self, canvas: Canvas, rgba: &mut [u8]) {
        let graphic = match canvas {
            Canvas::Landscape => &self.images.wide,
            Canvas::Portrait => &self.images.tall,
        };
        graphic.paint(rgba, self.elapsed, self.images.duration);
    }
}
struct Active {
    id: String,
    origin: Option<Origin>,
    gate: u64,
    scene: u64,
    renewed: Instant,
    start: Option<u64>,
    images: Arc<Images>,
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
            monitor::report(
                json!({"card_event":{"action":action,"revision":self.revision,
                "sample_48k":self.sample,"origin":card.origin,"seconds":card.images.duration.map(|v|v/48000).unwrap_or(0)}}),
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
    state: Mutex<State>,
    created: Instant,
}
impl Default for Controller {
    fn default() -> Self {
        Self {
            state: Default::default(),
            created: Instant::now(),
        }
    }
}
impl Controller {
    fn fresh(&self, issued_ms: u64) -> bool {
        (self.created.elapsed().as_millis() as u64)
            .checked_sub(issued_ms)
            .is_some_and(|ms| ms <= 3000)
    }
    pub fn snapshot(&self) -> Value {
        let s = self.state.lock().unwrap();
        let mut value = json!({"revision":s.revision,"now_ms":self.created.elapsed().as_millis() as u64,"last":s.last});
        if let Some(c) = &s.current {
            value["id"] = json!(c.id);
            value["origin"] = json!(c.origin);
            value["start_sample_48k"] = json!(c.start);
            value["remaining_ms"] = json!(c.images.duration.map(|n| {
                n.saturating_sub(s.sample.saturating_sub(c.start.unwrap_or(s.sample)))
                    .div_ceil(48)
            }));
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
        if let Some(origin) = edit.origin
            && !room
                .config
                .destinations
                .iter()
                .any(|d| d.id == origin.destination() && d.platform.studio_comments())
        {
            return Err("card source changed");
        }
        let resolution = room.config.video.resolution;
        let images = tokio::task::spawn_blocking(move || Self::prepare(&edit.spec, resolution))
            .await
            .map_err(|_| "card unavailable")??;
        // Font loading takes no live-state locks. Check the original approval
        // against the actual programme again after preparing both images.
        let gate = room.standby.permit()?;
        if gate.revision() != edit.gate
            || *stop.borrow()
            || !room
                .scenes
                .as_ref()
                .is_some_and(|s| s.can_resume(Some(edit.scene)))
        {
            return Err("card changed");
        }
        if let Some(origin) = edit.origin
            && !Self::sending(origin)
        {
            return Err("card source changed");
        }
        let mut s = controller.state.lock().unwrap();
        if s.revision != edit.expected
            || !controller.fresh(edit.issued_ms)
            || s.current.as_ref().is_some_and(|c| c.id == edit.id)
        {
            return Err("card changed");
        }
        s.event("replaced");
        s.revision += 1;
        s.last = None;
        s.current = Some(Active {
            id: edit.id,
            origin: edit.origin,
            scene: edit.scene,
            gate: edit.gate,
            start: None,
            renewed: controller.created + Duration::from_millis(edit.issued_ms),
            images: Arc::new(images),
        });
        Ok(s.revision)
    }
    fn prepare(spec: &Spec, resolution: Resolution) -> Result<Images> {
        let build = |canvas| Graphic::build(spec, canvas, resolution).map_err(|_| "invalid card");
        Ok(Images {
            wide: build(Canvas::Landscape)?,
            tall: build(Canvas::Portrait)?,
            duration: spec.duration(),
        })
    }
    fn sending(o: Origin) -> bool {
        monitor::connection_is_sending(&o.destination(), o.connection)
    }
    pub fn update(&self, id: &str, renew: Option<u64>) -> bool {
        let mut s = self.state.lock().unwrap();
        let Some(c) = s.current.as_mut().filter(|c| c.id == id) else {
            return false;
        };
        if let Some(issued) = renew {
            if c.origin.is_none() || !self.fresh(issued) || c.renewed.elapsed() >= LEASE {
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
    pub fn detach(&self) {
        // Invalidate even a show request still being rasterized.
        let mut s = self.state.lock().unwrap();
        s.remove("detached");
    }
    pub fn frame(&self, room: &Room, sample: u64, standby: crate::standby::Frame) -> Option<Frame> {
        // Read the scene before taking the card lock. A take in progress can
        // carry an already visible card, but cannot admit a new approval.
        let initial = {
            let s = self.state.lock().unwrap();
            let c = s.current.as_ref()?;
            c.start.is_none().then_some((s.revision, c.scene))
        };
        let ready = initial.is_none_or(|(_, scene)| {
            room.scenes
                .as_ref()
                .is_some_and(|s| s.can_resume(Some(scene)))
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
        } else if card.images.duration.is_some_and(|n| elapsed >= n) {
            Some("expired")
        } else if card.origin.is_some() && card.renewed.elapsed() >= LEASE {
            Some("controller_lost")
        } else if card.origin.is_some_and(|o| !Self::sending(o)) {
            Some("source_lost")
        } else {
            None
        };
        if let Some(why) = reason {
            s.remove(why);
            return None;
        }
        if card.start.is_none() {
            s.current.as_mut()?.start = Some(sample);
            s.event("shown");
        }
        Some(Frame {
            images: Arc::clone(&s.current.as_ref()?.images),
            elapsed,
        })
    }
}

#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;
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
            created: start,
            state: Mutex::new(State {
                revision: 1,
                current: Some(Active {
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
