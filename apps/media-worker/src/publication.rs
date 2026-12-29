//! Staged start for an independent studio session. A route set is immutable
//! for the life of its reservation. Only the enabled subset changes.
mod schedule;
use crate::{Room, monitor};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashSet, sync::Mutex, time::Instant};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Permit {
    issued_ms: u64,
    context: Context,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Context {
    programme: Programme,
    recording_run: u64,
    recording_state: String,
    #[serde(default)]
    edits: [u64; 7],
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Programme {
    Scene {
        version: u64,
        media: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timers: Option<u64>,
        playlist: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card_revision: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cue_revision: Option<u64>,
        automatic: Option<(u64, orange_program::scene::automation::Phase, bool)>,
        mix: u64,
        standby: u64,
        handoff: Option<u64>,
    },
    External {
        connection: u64,
        video_generation: u64,
    },
}

impl Context {
    fn read(s: &Value) -> Option<Self> {
        if s["source"] != "publishing" {
            return None;
        }
        let programme = match s["mode"].as_str()? {
            "external" => {
                let input = &s["ingest"];
                if input["video_age_ms"].as_u64()? > orange_program::viewing::SEND_PROGRESS_MS
                    || input["keyframes"].as_u64()? == 0
                    || input["video_ready"] != true
                {
                    return None;
                }
                Programme::External {
                    connection: input["connections"].as_u64()?,
                    video_generation: input["video_generation"].as_u64()?,
                }
            }
            "scene" => {
                let scene = &s["scene"];
                let mix = &s["mix"];
                if scene["pending"] != false
                    || scene["media_pending"] != false
                    || ["timers", "texts", "layer_mix", "slideshows"]
                        .iter()
                        .any(|k| scene[*k]["pending"] == true)
                    || s["card"]["rotation"]["pending"] == true
                    || s["standby"]["pending"] != false
                    || s["handoff"]["pending"] == true
                    || mix["input_mute"]["pending"] == true
                    || mix["applied_version"] != mix["version"]
                {
                    return None;
                }
                Programme::Scene {
                    version: scene["version"].as_u64()?,
                    media: scene["media_revision"].as_u64()?,
                    timers: scene["timers"]["revision"].as_u64().filter(|n| *n > 0),
                    playlist: scene["playlist"]["event"]["revision"].as_u64(),
                    card_revision: s["card"]["revision"].as_u64(),
                    cue_revision: scene["card_sync"]["revision"].as_u64(),
                    automatic: if scene["automatic"].is_null() {
                        None
                    } else {
                        let plan = &scene["automatic"];
                        Some((
                            plan["event"]["revision"].as_u64()?,
                            serde_json::from_value(plan["event"]["phase"].clone()).ok()?,
                            plan["immediate"] == true,
                        ))
                    },
                    mix: mix["version"].as_u64()?,
                    standby: s["standby"]["revision"].as_u64()?,
                    handoff: s["handoff"]["revision"].as_u64(),
                }
            }
            _ => return None,
        };
        Some(Self {
            programme,
            recording_run: s["recording"]["run"].as_u64()?,
            recording_state: s["recording"]["state"].as_str()?.to_owned(),
            edits: [
                &s["scene"]["texts"],
                &s["scene"]["layer_mix"],
                &s["scene"]["slideshows"],
                &s["live_captions"],
                &s["mix"]["input_mute"]["last"],
                &s["media_fade"],
                &s["end_timer"],
            ]
            .map(|v| v["revision"].as_u64().unwrap_or(0)),
        })
    }
}

pub struct Controller {
    clock: Instant,
    state: Mutex<schedule::State>,
}
impl Default for Controller {
    fn default() -> Self {
        Self {
            clock: Instant::now(),
            state: Default::default(),
        }
    }
}

fn selection<'a>(
    configured: impl Iterator<Item = &'a str>,
    ids: &[String],
) -> Result<Vec<bool>, &'static str> {
    let mut chosen = ids.iter().map(String::as_str).collect::<HashSet<_>>();
    if ids.len() > 16 || chosen.len() != ids.len() {
        return Err("invalid publish selection");
    }
    let mask = configured.map(|id| chosen.remove(id)).collect();
    if !chosen.is_empty() {
        return Err("invalid publish selection");
    }
    Ok(mask)
}

fn confirmed(permit: Option<Permit>, context: Option<Context>, now: u64) -> bool {
    permit.is_some_and(|p| {
        Some(p.context) == context
            && now
                .checked_sub(p.issued_ms)
                .is_some_and(|elapsed| elapsed <= 3000)
    })
}

impl Controller {
    fn now(&self) -> u64 {
        self.clock.elapsed().as_millis() as u64
    }

    pub fn snapshot(&self, read: impl FnOnce() -> Value) -> Value {
        // Serialize only operator edits and snapshots. The encoders, recorder
        // and publishers never wait for a route review.
        let review = self.state.lock().unwrap();
        let mut state = read();
        let permit = Context::read(&state).map(|context| Permit {
            issued_ms: self.now(),
            context,
        });
        let schedules = review.schedules();
        // Keep the single-plan projection for earlier studio clients.
        let mut primary = schedules
            .first()
            .cloned()
            .or_else(|| review.last().map(|event| json!({"event":event})));
        if let Some(fields) = primary
            .as_mut()
            .and_then(|plan| plan["event"].as_object_mut())
        {
            fields.remove("paired_at");
        }
        state["publication"] = json!({"revision":review.revision,"permit":permit,"schedule_version":1,
            "route_windows":true,"retime_windows":true,"schedules":schedules,"schedule":primary,"last":review.last(),
            "can_schedule_start":schedule::ready(&state)});
        state
    }

    pub fn apply(
        &self,
        room: &Room,
        expected: u64,
        ids: Vec<String>,
        permit: Option<Permit>,
    ) -> Result<Value, &'static str> {
        let mut review = self.state.lock().unwrap();
        let next = review.next(expected)?;
        let routes = &room.config.destinations;
        let enabled = selection(routes.iter().map(|d| d.id.as_str()), &ids)?;
        let changed = room
            .switches
            .iter()
            .zip(&enabled)
            .any(|(switch, &on)| switch.enabled() != on);
        if !changed {
            return Err("publish selection changed");
        }
        let adding = room
            .switches
            .iter()
            .zip(&enabled)
            .any(|(switch, &on)| on && !switch.enabled());
        if adding && review.armed() {
            return Err("publish selection changed");
        }
        // Never make stopping a route depend on a working source.
        if adding
            && !confirmed(
                permit,
                Context::read(&crate::snapshot(room, false, None, None)),
                self.now(),
            )
        {
            return Err("publication review required");
        }

        review.manual(&enabled);
        Self::switch(room, &enabled);
        review.revision = next;
        Ok(json!({"publication_revision":next,"enabled_count":ids.len()}))
    }

    fn switch(room: &Room, enabled: &[bool]) {
        let routes = &room.config.destinations;
        // No fallible work remains. First disarm removed routes. Unchanged
        // publishers retain their socket, retry counter and recording feed.
        for wanted in [false, true] {
            for ((switch, d), &on) in room.switches.iter().zip(routes).zip(enabled) {
                if on != wanted || switch.enabled() == on {
                    continue;
                }
                switch.set(on);
                monitor::report(json!({"destination":d.id,"enabled":on}));
            }
        }
        monitor::report(
            json!({"studio_publication":"changed","count":enabled.iter().filter(|&&on|on).count()}),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene() -> Value {
        json!({"source":"publishing","mode":"scene","scene":{"version":3,"pending":false,"media_revision":1,"media_pending":false},
            "standby":{"revision":5,"pending":false},"mix":{"version":2,"applied_version":2},
            "recording":{"run":7,"state":"recording"}})
    }

    #[test]
    fn reviewed_route_set_cannot_survive_a_changed_programme_or_expired_snapshot() {
        let permit = Permit {
            issued_ms: 100,
            context: Context::read(&scene()).unwrap(),
        };
        let ok = |s: &Value, t| confirmed(Some(permit.clone()), Context::read(s), t);
        assert!(ok(&scene(), 3100));
        assert!(!ok(&scene(), 3101) && !ok(&scene(), 99));
        for (part, name, value) in [
            ("scene", "pending", json!(true)),
            ("scene", "version", json!(4)),
            ("card", "revision", json!(1)),
            ("scene", "media_revision", json!(2)),
            ("scene", "timers", json!({"revision":2})),
            ("scene", "timers", json!({"pending":true})),
            ("scene", "playlist", json!({"event":{"revision":3}})),
            (
                "scene",
                "automatic",
                json!({"event":{"revision":1,"phase":"armed"}}),
            ),
            ("standby", "revision", json!(6)),
            ("mix", "version", json!(3)),
            ("mix", "input_mute", json!({"last":{"revision":1}})),
            ("mix", "input_mute", json!({"pending":true})),
            ("handoff", "revision", json!(1)),
            ("recording", "state", json!("failed")),
            ("recording", "run", json!(8)),
        ] {
            let mut s = scene();
            s[part][name] = value;
            assert!(!ok(&s, 200));
        }
    }

    #[test]
    fn external_start_requires_current_input_and_fresh_keyed_video() {
        let mut s = scene();
        s["mode"] = json!("external");
        s["ingest"] = json!({"connections":2,"video_age_ms":100,"keyframes":1,"video_ready":true,"video_generation":0});
        let p = Permit {
            issued_ms: 200,
            context: Context::read(&s).unwrap(),
        };
        s["ingest"]["video_ready"] = false.into();
        assert!(Context::read(&s).is_none());
        s["ingest"]["video_ready"] = true.into();
        s["ingest"]["video_generation"] = 1.into();
        assert!(!confirmed(Some(p.clone()), Context::read(&s), 250));
        s["ingest"]["video_generation"] = 0.into();
        s["ingest"]["connections"] = 3.into();
        assert!(!confirmed(Some(p), Context::read(&s), 250));
        s["ingest"]["video_age_ms"] = 3001.into();
        assert!(Context::read(&s).is_none());
        s["ingest"]["video_age_ms"] = 4.into();
        s["ingest"]["keyframes"] = 0.into();
        assert!(Context::read(&s).is_none());
    }

    #[test]
    fn validate_entire_route_selection_before_touching_switches() {
        let mask = |ids: &[&str]| {
            selection(
                ["first", "second", "third"].into_iter(),
                &ids.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            )
        };
        assert_eq!(mask(&["third", "first"]).unwrap(), [true, false, true]);
        assert_eq!(mask(&[]).unwrap(), [false; 3]);
        assert!(mask(&["first", "first"]).is_err());
        assert!(mask(&["second", "unknown"]).is_err());
    }
}
