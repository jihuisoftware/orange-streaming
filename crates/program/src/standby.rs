//! The built-in slate and frozen, device-independent emergency scenes.
use crate::{
    canvas::Canvas,
    scene::{Compositor, Input, Pictures, Rect, Scene},
    video::Resolution,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slate {
    pub message: String,
}
/// Create a separate visual-only copy. Even a hidden live layer must not
/// re-open a source or introduce a second actor into the emergency path.
pub fn silent_copy(scene: &Scene) -> Result<Scene, &'static str> {
    scene.validate()?;
    let mut copy = scene.clone();
    copy.tone = false;
    for layer in &mut copy.layers {
        match &mut layer.input {
            Input::Capture { .. } | Input::Avatar { .. } => {
                return Err("备用场景不能含采集或角色图层，包括隐藏图层");
            }
            Input::Media { clip } => {
                clip.audio.muted = true;
                clip.repeat = true;
                clip.hide_at_end = false;
                clip.sends = crate::scene::media::Sends {
                    stream: false,
                    recording: false,
                    monitor: false,
                };
            }
            _ => {}
        }
    }
    copy.layers
        .retain(|layer| !matches!(&layer.input,Input::Media{clip} if !clip.file.format.video()));
    copy.validate()?;
    Ok(copy)
}

impl Default for Slate {
    fn default() -> Self {
        Self {
            message: "直播稍后继续".into(),
        }
    }
}
impl Slate {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.message.trim().is_empty()
            || self.message.chars().count() > 24
            || self.message.chars().any(char::is_control)
        {
            return Err("备用画面提示语应为 1–24 个可见字符");
        }
        Ok(())
    }
    pub fn render(
        &self,
        canvas: Canvas,
        resolution: Resolution,
    ) -> Result<(Vec<u8>, bool), &'static str> {
        self.validate()?;
        let mut scene = Scene::new(1, "备用画面".into());
        scene.add(Input::Solid { rgb: [19, 29, 42] })?;
        let (w, h) = resolution.size(canvas);
        let unit = w.min(h);
        let mut place = |input, x, y, width, height| -> Result<(), &'static str> {
            scene.add(input)?;
            scene.layers.last_mut().unwrap().layout_mut(canvas).bounds = Rect {
                x,
                y,
                w: width,
                h: height,
            };
            Ok(())
        };
        let bar = (unit * 32 / w) as u16;
        let height = (unit * 110 / h) as u16;
        for x in [100, 100 + bar * 2] {
            place(
                Input::Solid {
                    rgb: [255, 144, 65],
                },
                x,
                470 - height,
                bar,
                height,
            )?;
        }
        place(
            Input::Text {
                text: self.message.trim().into(),
                size: (unit / 11) as u16,
                rgb: [247, 249, 252],
            },
            100,
            500,
            800,
            145,
        )?;
        let raster = |s: &Scene| {
            Compositor::at_resolution(s, canvas, false, &Pictures::default(), resolution)
        };
        let (mut painter, has_text) = match raster(&scene) {
            Ok(p) => (p, true),
            Err(_) => {
                scene.layers.pop();
                (raster(&scene)?, false)
            }
        };
        let mut pixels = vec![0; (w * h * 4) as usize];
        painter.render(0, &mut pixels);
        Ok((pixels, has_text))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_text_never_reaches_the_programme() {
        for text in [" ", "two\nlines", &"橙".repeat(25)] {
            assert!(
                Slate {
                    message: text.into()
                }
                .validate()
                .is_err()
            );
        }
    }
    #[test]
    fn copy_has_no_live_sources_or_audio_even_for_hidden_layers() {
        use crate::scene::{
            capture::Kind,
            media::{Clip, Format, MediaFile},
        };
        let mut source = Scene::new(7, "副本".into());
        source.add(Input::Pattern).unwrap();
        source.tone = true;
        for format in [Format::Mp4, Format::Wav] {
            source
                .add(Input::Media {
                    clip: Clip::new(MediaFile {
                        format,
                        digest: "a".repeat(64),
                    }),
                })
                .unwrap();
        }
        let copy = silent_copy(&source).unwrap();
        assert!(source.tone && !copy.tone);
        assert_eq!(source.clips().count(), 2);
        assert_eq!(copy.clips().count(), 1);
        let (_, clip) = copy.clips().next().unwrap();
        assert!(clip.repeat && clip.audio.muted && !clip.hide_at_end);
        assert_eq!(clip.sends.destinations(), [false; 3]);
        assert_eq!(silent_copy(&copy).unwrap(), copy);
        for input in [
            Input::Avatar {
                digest: "b".repeat(64),
            },
            Input::Capture {
                source: Kind::Camera,
                target: None,
                stretch: false,
                standby_on_loss: false,
            },
        ] {
            let mut bad = copy.clone();
            bad.add(input).unwrap();
            let layer = bad.layers.last_mut().unwrap();
            layer.portrait.visible = false;
            layer.landscape.visible = false;
            assert!(bad.validate().is_ok());
            assert!(silent_copy(&bad).is_err());
        }
    }
    #[test]
    fn opaque_even_without_a_font() {
        for c in [Canvas::Landscape, Canvas::Portrait] {
            let (rgba, text) = Slate {
                message: "\u{10FFFF}".into(),
            }
            .render(c, Resolution::default())
            .unwrap();
            assert!(!text);
            assert!(rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
            assert!(rgba.as_chunks::<4>().0.iter().any(|p| p[0] > 230));
        }
    }
}
