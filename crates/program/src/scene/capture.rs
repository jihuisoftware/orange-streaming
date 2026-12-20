//! A saved layer describes a logical source. Native target identities exist
//! only in memory and in the local controller's authenticated launch/take data.
pub mod health;
use super::{Input, Scene};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Window,
    Display,
    Camera,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Target {
    #[cfg(any(test, target_os = "macos"))]
    MacWindow {
        id: u32,
        pid: u32,
        bundle: String,
    },
    Window {
        handle: u64,
        process: u32,
        thread: u32,
        class: String,
    },
    Display {
        handle: u64,
        device: String,
    },
    Camera {
        group: String,
        stream: String,
        max_width: u16,
        fps: u8,
    },
}
impl Target {
    /// Per-layer size and pacing are settings, not the camera's identity.
    pub fn same_source(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Camera {
                    group: g,
                    stream: s,
                    ..
                },
                Self::Camera { group, stream, .. },
            ) => g == group && s == stream,
            _ => self == other,
        }
    }
    pub fn kind(&self) -> Kind {
        match self {
            #[cfg(any(test, target_os = "macos"))]
            Self::MacWindow { .. } => Kind::Window,
            Self::Window { .. } => Kind::Window,
            Self::Display { .. } => Kind::Display,
            Self::Camera { .. } => Kind::Camera,
        }
    }
    pub fn valid(&self) -> bool {
        match self {
            #[cfg(any(test, target_os = "macos"))]
            Self::MacWindow { id, pid, bundle } => {
                *id != 0
                    && *pid != 0
                    && !bundle.is_empty()
                    && bundle.len() <= 1024
                    && !bundle.contains('\0')
            }
            Self::Window {
                handle,
                process,
                thread,
                class,
            } => {
                *handle != 0
                    && *process != 0
                    && *thread != 0
                    && !class.is_empty()
                    && class.len() <= 1024
            }
            Self::Display { handle, device } => {
                *handle != 0 && !device.is_empty() && device.len() <= 128
            }
            Self::Camera {
                group,
                stream,
                max_width,
                fps,
            } => {
                [group, stream]
                    .iter()
                    .all(|id| !id.is_empty() && id.len() <= 1536 && !id.contains('\0'))
                    && matches!(max_width, 640 | 1280 | 1920)
                    && matches!(fps, 15 | 25 | 30)
            }
        }
    }
}
pub type Bindings = BTreeMap<u32, Target>;
pub type Frames = BTreeMap<u32, Arc<image::RgbaImage>>;

/// Diagnostic identity stays independent of local window handles or device names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Loss {
    pub scene: u32,
    pub layer: u32,
    pub source: Kind,
}
impl Loss {
    pub fn description(self) -> String {
        let label = match self.source {
            Kind::Window => "窗口",
            Kind::Display => "显示器",
            Kind::Camera => "摄像头",
        };
        format!("场景 #{} · {label} #{}", self.scene, self.layer)
    }
}
impl Scene {
    pub fn capture_guard(
        &self,
        canvases: &[crate::canvas::Canvas],
        frames: &Frames,
    ) -> Option<Loss> {
        self.layers.iter().find_map(|l| {
            let Input::Capture {
                source,
                standby_on_loss: true,
                ..
            } = l.input
            else {
                return None;
            };
            if frames.contains_key(&l.id)
                || !canvases.iter().any(|&c| {
                    let layout = l.layout(c);
                    layout.visible && layout.opacity != 0
                })
            {
                return None;
            }
            Some(Loss {
                scene: self.id,
                layer: l.id,
                source,
            })
        })
    }
    pub fn guards_capture(&self) -> bool {
        self.layers.iter().any(|l| {
            l.needs_capture()
                && matches!(
                    l.input,
                    Input::Capture {
                        standby_on_loss: true,
                        ..
                    }
                )
        })
    }

    pub fn bindings(&self) -> Bindings {
        self.layers
            .iter()
            .filter_map(|l| match &l.input {
                Input::Capture {
                    target: Some(t),
                    source,
                    ..
                } if l.needs_capture() && t.kind() == *source && t.valid() => {
                    Some((l.id, t.clone()))
                }
                _ => None,
            })
            .collect()
    }
    pub fn bind(&mut self, mut bindings: Bindings) -> Result<(), &'static str> {
        self.validate()?;
        for layer in &self.layers {
            if layer.needs_capture()
                && let Input::Capture { source, .. } = &layer.input
                && !bindings
                    .get(&layer.id)
                    .is_some_and(|t| t.kind() == *source && t.valid())
            {
                return Err("请重新选择采集来源");
            }
        }
        if bindings.len() != self.layers.iter().filter(|l| l.needs_capture()).count() {
            return Err("采集来源与场景不匹配");
        }
        for layer in &mut self.layers {
            if let Input::Capture { target, .. } = &mut layer.input {
                *target = bindings.remove(&layer.id);
            }
        }
        Ok(())
    }
}
impl super::Layer {
    pub fn needs_capture(&self) -> bool {
        matches!(self.input, Input::Capture { .. })
            && [self.landscape, self.portrait]
                .iter()
                .any(|l| l.visible && l.opacity != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guard_only_requires_visible_layers_on_selected_outputs() {
        use crate::canvas::Canvas::{Landscape, Portrait};
        for source in [Kind::Camera, Kind::Window, Kind::Display] {
            let mut s = Scene::new(7, "讲解".into());
            let id = s
                .add(Input::Capture {
                    source,
                    stretch: false,
                    standby_on_loss: false,
                    target: None,
                })
                .unwrap();
            let empty = Frames::new();
            let json = serde_json::to_string(&s).unwrap();
            assert!(!json.contains("standby_on_loss"));
            let mut s: Scene = serde_json::from_str(&json).unwrap();
            assert!(s.capture_guard(&[Landscape], &empty).is_none());
            if let Input::Capture {
                standby_on_loss, ..
            } = &mut s.layers[0].input
            {
                *standby_on_loss = true;
            }
            let loss = Some(Loss {
                scene: 7,
                layer: id,
                source,
            });
            assert_eq!(s.capture_guard(&[Portrait, Landscape], &empty), loss);
            s.layers[0].landscape.visible = false;
            assert!(s.capture_guard(&[Landscape], &empty).is_none());
            assert_eq!(s.capture_guard(&[Landscape, Portrait], &empty), loss);
            let frames = Frames::from([(id, Arc::new(image::RgbaImage::new(1, 1)))]);
            assert!(s.capture_guard(&[Portrait], &frames).is_none());
            s.layers[0].portrait.opacity = 0;
            assert!(!s.guards_capture());
            assert!(s.capture_guard(&[Portrait], &empty).is_none());
        }
    }
    #[test]
    fn camera_is_unbound_on_reopen_and_has_explicit_limits() {
        let mut scene = Scene::new(2, "camera".into());
        let id = scene
            .add(Input::Capture {
                standby_on_loss: false,
                source: Kind::Camera,
                stretch: false,
                target: None,
            })
            .unwrap();
        let camera = |fps| Target::Camera {
            group: "test-camera".into(),
            stream: "test-stream".into(),
            max_width: 1280,
            fps,
        };
        assert!(scene.bind(Bindings::from([(id, camera(0))])).is_err());
        scene.bind(Bindings::from([(id, camera(25))])).unwrap();
        let json = serde_json::to_string(&scene).unwrap();
        assert!(!json.contains("test-camera") && !json.contains("test-stream"));
        let restored: Scene = serde_json::from_str(&json).unwrap();
        assert!(restored.bindings().is_empty());
    }
    #[test]
    fn identities_are_transient_and_cannot_escalate_to_screen() {
        let mut scene = Scene::new(1, "采集".into());
        let target = Target::Window {
            handle: 42,
            process: 1,
            thread: 8,
            class: "my-private-class".into(),
        };
        let id = scene
            .add(Input::Capture {
                standby_on_loss: false,
                source: Kind::Window,
                stretch: false,
                target: Some(target),
            })
            .unwrap();
        let raw = serde_json::to_string(&scene).unwrap();
        assert!(!raw.contains("private") && !raw.contains("handle"));
        let mut restored: Scene = serde_json::from_str(&raw).unwrap();
        assert!(restored.bind(Bindings::new()).is_err());
        assert!(
            restored
                .bind(Bindings::from([(
                    id,
                    Target::Display {
                        handle: 1,
                        device: "display1".into()
                    }
                )]))
                .is_err()
        );
        restored.bind(scene.bindings()).unwrap();
        assert_eq!(restored, scene);
        restored.layers[0].landscape.visible = false;
        restored.layers[0].portrait.visible = false;
        assert!(restored.bindings().is_empty());
    }
}

#[cfg(test)]
mod mac_identity_tests {
    use super::*;
    #[test]
    fn window_key_does_not_transfer_or_rebind_a_different_process() {
        let original = Target::MacWindow {
            id: 14,
            pid: 85,
            bundle: "example.private-window".into(),
        };
        assert!(original.valid());
        for candidate in [
            Target::MacWindow {
                id: 14,
                pid: 86,
                bundle: "example.private-window".into(),
            },
            Target::MacWindow {
                id: 15,
                pid: 85,
                bundle: "example.private-window".into(),
            },
            Target::MacWindow {
                id: 14,
                pid: 85,
                bundle: "example.replacement".into(),
            },
            Target::Display {
                handle: 14,
                device: "screen".into(),
            },
        ] {
            assert!(!original.same_source(&candidate));
        }
        let mut scene = Scene::new(1, "演示".into());
        scene
            .add(Input::Capture {
                source: Kind::Window,
                standby_on_loss: true,
                stretch: false,
                target: Some(original),
            })
            .unwrap();
        assert_eq!(scene.bindings().len(), 1);
        let saved = serde_json::to_string(&scene).unwrap();
        assert!(
            !saved.contains("private-window")
                && !saved.contains("pid")
                && !saved.contains("bundle")
        );
        let mut imported: Scene = serde_json::from_str(&saved).unwrap();
        assert!(imported.bindings().is_empty());
        assert!(
            imported
                .bind(
                    [(
                        1,
                        Target::Display {
                            handle: 1,
                            device: "test".into()
                        }
                    )]
                    .into()
                )
                .is_err()
        );
    }
    #[test]
    fn camera_settings_do_not_change_the_physical_source() {
        let id = |name: &str, fps: u8| Target::Camera {
            group: name.into(),
            stream: "built-in-video".into(),
            max_width: 1280,
            fps,
        };
        assert!(id("first", 25).same_source(&id("first", 30)));
        assert!(!id("first", 25).same_source(&id("other", 25)));
    }
}
