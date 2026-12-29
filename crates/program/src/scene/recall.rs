//! Session-local references to completed scene visits. No source values
//! or copies of the scene are retained by this list.
use super::Scene;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const LIMIT: usize = 6;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Visit {
    pub id: u32,
    pub version: u64,
    pub sample_48k: u64,
    stamp: String,
}

fn stamp(scene: &Scene) -> Option<String> {
    // Target bindings are deliberately absent from the portable scene JSON.
    // Use the same sorted active set that accompanies a local take.
    let bindings = scene.bindings();
    if bindings.len() != scene.layers.iter().filter(|l| l.needs_capture()).count() {
        return None;
    }
    let data = serde_json::to_vec(&(scene, bindings)).ok()?;
    Some(format!("{:x}", Sha256::digest(data)))
}

impl Visit {
    pub fn matches(&self, scene: &Scene) -> bool {
        self.id == scene.id && stamp(scene).as_ref() == Some(&self.stamp)
    }
}

#[derive(Default)]
pub struct Recent(Vec<Visit>);

impl Recent {
    /// Call only at the commit point, once both programme canvases have
    /// finished the take. Re-entering the current scene isn't a new choice.
    pub fn leave(&mut self, scene: &Scene, version: u64, sample_48k: u64, incoming: u32) {
        self.0.retain(|v| v.id != scene.id && v.id != incoming);
        if scene.id == incoming {
            return;
        }
        if let Some(stamp) = stamp(scene) {
            self.0.truncate(LIMIT - 1);
            self.0.insert(
                0,
                Visit {
                    id: scene.id,
                    version,
                    sample_48k,
                    stamp,
                },
            );
        }
    }

    pub fn visits(&self) -> &[Visit] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{
        Input,
        capture::{Kind, Target},
    };

    #[test]
    fn bounded_recency_keeps_only_the_latest_distinct_departures() {
        let mut recent = Recent::default();
        for id in 1..=9 {
            recent.leave(
                &Scene::new(id, "same name".into()),
                (id - 1).into(),
                u64::from(id) * 1920,
                id + 1,
            );
        }
        let ids = |r: &Recent| r.visits().iter().map(|v| v.id).collect::<Vec<_>>();
        assert_eq!(ids(&recent), [9, 8, 7, 6, 5, 4]);
        let current = Scene::new(10, "current".into());
        recent.leave(&current, 9, 20000, 10);
        assert_eq!(ids(&recent), [9, 8, 7, 6, 5, 4]);
        recent.leave(&current, 10, 30000, 7);
        assert_eq!(ids(&recent), [10, 9, 8, 6, 5, 4]);
        assert_eq!(recent.visits()[0].version, 10);
        assert_eq!(recent.visits()[0].sample_48k, 30000);
    }

    #[test]
    fn a_changed_device_or_layout_does_not_match_and_no_label_is_sent() {
        let mut s = Scene::new(1, "private-scene".into());
        s.add(Input::Capture {
            source: Kind::Window,
            standby_on_loss: true,
            stretch: false,
            target: Some(Target::Window {
                handle: 1234,
                process: 44,
                thread: 99,
                class: "private-window".into(),
            }),
        })
        .unwrap();
        let mut recent = Recent::default();
        recent.leave(&s, 0, 0, 2);
        let data = serde_json::to_string(recent.visits()).unwrap();
        assert!(!data.contains("private") && !data.contains("class") && !data.contains("handle"));
        let v = &serde_json::from_str::<Vec<Visit>>(&data).unwrap()[0];
        assert!(v.matches(&s));
        let mut changed = s.clone();
        changed.layers[0].portrait.visible = false;
        assert!(!v.matches(&changed));
        let original = serde_json::to_vec(&s).unwrap();
        if let Input::Capture {
            target: Some(Target::Window { handle, .. }),
            ..
        } = &mut s.layers[0].input
        {
            *handle += 1;
        }
        assert_eq!(serde_json::to_vec(&s).unwrap(), original);
        assert!(!v.matches(&s));
        let without: Scene = serde_json::from_slice(&original).unwrap();
        assert!(!v.matches(&without));
    }
}
