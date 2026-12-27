//! On-screen scene time. The transport and the compositor share the same
//! sample origin. Reading or displaying a clock never operates an output.
pub mod live;
use super::{Input, Scene};
use crate::end_timer::MAX_SECONDS;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Finish {
    #[default]
    Zero,
    Hide,
    Message {
        text: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Timer {
    /// None counts up from the first frame. Some counts down to zero.
    pub countdown: Option<u32>,
    pub rgb: [u8; 3],
    pub size: u16,
    pub warning_seconds: u32,
    pub warning_rgb: [u8; 3],
    pub bar: bool,
    pub finish: Finish,
}

impl Default for Timer {
    fn default() -> Self {
        Self {
            countdown: Some(60),
            rgb: [255; 3],
            size: 112,
            warning_seconds: 10,
            warning_rgb: [255, 159, 77],
            bar: true,
            finish: Finish::Zero,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reading {
    Time(u32),
    Hidden,
    Message,
}

impl Timer {
    pub(super) fn validate(&self) -> Result<(), &'static str> {
        if !(12..=160).contains(&self.size)
            || self.warning_seconds > MAX_SECONDS
            || self
                .countdown
                .is_some_and(|s| !(1..=MAX_SECONDS).contains(&s))
        {
            return Err("计时器字号或时长超出范围");
        }
        if let Finish::Message { text } = &self.finish
            && (text.trim().is_empty()
                || text.chars().count() > 32
                || text.chars().any(char::is_control))
        {
            return Err("计时结束文字需要 1–32 个可见字符");
        }
        Ok(())
    }

    pub(super) fn reading(&self, elapsed: u64) -> Reading {
        let passed = (elapsed / 48_000).min(u64::from(MAX_SECONDS)) as u32;
        let Some(seconds) = self.countdown else {
            return Reading::Time(passed);
        };
        if passed < seconds {
            return Reading::Time(seconds - passed);
        }
        match self.finish {
            Finish::Zero => Reading::Time(0),
            Finish::Hide => Reading::Hidden,
            Finish::Message { .. } => Reading::Message,
        }
    }

    pub fn digits(&self, seconds: u32) -> String {
        if self.countdown.is_some_and(|t| t < 3600) {
            format!("{:02}:{:02}", seconds / 60, seconds % 60)
        } else {
            crate::end_timer::duration(seconds)
        }
    }
}

impl Scene {
    /// Only an enabled countdown on at least one layout can be selected.
    /// Animation can intentionally hide the digits during part of a take.
    pub fn countdowns(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.layers.iter().filter_map(|l| {
            let Input::Timer { timer } = &l.input else {
                return None;
            };
            let seconds = timer.countdown?;
            [l.landscape, l.portrait]
                .iter()
                .any(|v| v.visible && v.opacity > 0)
                .then_some((l.id, seconds))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn hidden_timers_clear_the_border_and_scrubbing_repaints_each_reading() {
        use crate::canvas::Canvas;
        use crate::scene::{Compositor, capture::Frames, motion::Clock};
        let mut scene = Scene::new(1, "Timer".into());
        scene.background = [0; 3];
        scene
            .add(Input::Timer {
                timer: Timer {
                    countdown: Some(3),
                    warning_seconds: 1,
                    finish: Finish::Hide,
                    ..Default::default()
                },
            })
            .unwrap();
        for canvas in [Canvas::Landscape, Canvas::Portrait] {
            scene.layers[0].layout_mut(canvas).effects.border = 15;
            let mut mixer = Compositor::prepare(&scene, canvas, true).unwrap();
            let [w, h] = mixer.size();
            let draw = |m: &mut Compositor, t| {
                let mut pixels = vec![0; w * h * 4];
                m.render_scene(
                    999_999,
                    Clock::Inspect(t),
                    &mut pixels,
                    &Frames::default(),
                    |_| (None, 10_000),
                );
                pixels
            };
            let first = draw(&mut mixer, 0);
            assert_eq!(draw(&mut mixer, 47_999), first);
            assert_ne!(draw(&mut mixer, 48_000), first);
            let warning = draw(&mut mixer, 96_000);
            assert!(
                warning
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[0] > 200 && p[2] < 100)
            );
            assert!(
                draw(&mut mixer, 144_000)
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| *p == [0, 0, 0, 255])
            );
            assert_eq!(draw(&mut mixer, 0), first);
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn elapsed_display_advances_and_completion_text_holds_until_reentry() {
        use crate::canvas::Canvas;
        use crate::scene::Compositor;
        let mut scene = Scene::new(1, "Clock".into());
        scene
            .add(Input::Timer {
                timer: Timer {
                    countdown: None,
                    ..Default::default()
                },
            })
            .unwrap();
        let render = |scene: &Scene, seconds: u64| {
            let mut mixer = Compositor::prepare(scene, Canvas::Landscape, true).unwrap();
            let mut pixels = vec![0; 320 * 180 * 4];
            mixer.render(seconds * 48_000, &mut pixels);
            pixels
        };
        assert_ne!(render(&scene, 0), render(&scene, 1));
        assert_ne!(render(&scene, 3599), render(&scene, 3600));
        if let Input::Timer { timer } = &mut scene.layers[0].input {
            timer.countdown = Some(2);
            timer.finish = Finish::Message {
                text: "欢迎".into(),
            };
        }
        assert_ne!(render(&scene, 1), render(&scene, 2));
        assert_eq!(render(&scene, 2), render(&scene, 10000));
    }

    #[test]
    fn sampled_countdown_ceil_and_count_up_floor_never_wrap() {
        let mut timer = Timer::default();
        assert_eq!(timer.reading(0), Reading::Time(60));
        assert_eq!(timer.reading(47999), Reading::Time(60));
        assert_eq!(timer.reading(48000), Reading::Time(59));
        assert_eq!(timer.reading(60 * 48000 - 1), Reading::Time(1));
        assert_eq!(timer.reading(60 * 48000), Reading::Time(0));
        assert_eq!(timer.digits(59), "00:59");
        timer.finish = Finish::Message {
            text: "开始".into(),
        };
        assert_eq!(timer.reading(u64::MAX), Reading::Message);
        timer.finish = Finish::Hide;
        assert_eq!(timer.reading(60 * 48000), Reading::Hidden);
        timer.countdown = Some(3600);
        assert_eq!(timer.digits(3599), "00:59:59");
        timer.countdown = None;
        assert_eq!(timer.reading(47999), Reading::Time(0));
        assert_eq!(timer.reading(48000), Reading::Time(1));
        assert_eq!(timer.reading(u64::MAX), Reading::Time(MAX_SECONDS));
        assert_eq!(timer.digits(MAX_SECONDS), "999:59:59");
    }
    #[test]
    fn rejects_unbounded_inputs_and_only_offers_visible_countdowns() {
        let mut scene = Scene::new(1, "Clock".into());
        let mut timer = Timer::default();
        for value in [0, MAX_SECONDS + 1] {
            timer.countdown = Some(value);
            assert!(timer.validate().is_err());
        }
        timer.countdown = Some(5);
        for text in [String::new(), " ".into(), "a\nb".into(), "a".repeat(33)] {
            timer.finish = Finish::Message { text };
            assert!(timer.validate().is_err());
        }
        timer.finish = Finish::Zero;
        scene.add(Input::Timer { timer }).unwrap();
        scene.layers[0].landscape.visible = false;
        assert_eq!(scene.countdowns().next(), Some((1, 5)));
        scene.layers[0].portrait.opacity = 0;
        assert!(scene.countdowns().next().is_none());
    }
}
