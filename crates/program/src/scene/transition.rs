//! The transition clock runs on programme samples, never render wall time.
use serde::{Deserialize, Serialize};
mod motion;

/// Opaque sRGB colours carried by the transition, independent of the room's assets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    pub main: [u8; 3],
    pub accent: [u8; 3],
}
impl Palette {
    pub const ORANGE: Self = Self {
        main: [242, 105, 33],
        accent: [255, 226, 157],
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    #[default]
    Cut,
    Dissolve,
    FadeBlack,
    WipeRight,
    WipeLeft,
    FadeWhite,
    WipeUp,
    WipeDown,
    PushLeft,
    PushRight,
    PushUp,
    PushDown,
    SplitOpen,
    SplitClose,
    IrisOpen,
    IrisClose,
    FadeColor([u8; 3]),
    SweepRight(Palette),
    SweepLeft(Palette),
    DiamondOpen(Palette),
    CoverLeft,
    CoverRight,
    CoverUp,
    CoverDown,
    RevealLeft,
    RevealRight,
    RevealUp,
    RevealDown,
    GrowBottomLeft,
    ShrinkBottomLeft,
    GrowBottomRight,
    ShrinkBottomRight,
}
impl Effect {
    pub const ALL: [Self; 32] = [
        Self::Cut,
        Self::Dissolve,
        Self::FadeBlack,
        Self::WipeRight,
        Self::WipeLeft,
        Self::FadeWhite,
        Self::WipeUp,
        Self::WipeDown,
        Self::PushLeft,
        Self::PushRight,
        Self::PushUp,
        Self::PushDown,
        Self::SplitOpen,
        Self::SplitClose,
        Self::IrisOpen,
        Self::IrisClose,
        Self::FadeColor(Palette::ORANGE.main),
        Self::SweepRight(Palette::ORANGE),
        Self::SweepLeft(Palette::ORANGE),
        Self::DiamondOpen(Palette::ORANGE),
        Self::CoverLeft,
        Self::CoverRight,
        Self::CoverUp,
        Self::CoverDown,
        Self::RevealLeft,
        Self::RevealRight,
        Self::RevealUp,
        Self::RevealDown,
        Self::GrowBottomLeft,
        Self::ShrinkBottomLeft,
        Self::GrowBottomRight,
        Self::ShrinkBottomRight,
    ];
    pub fn is_zoom(self) -> bool {
        matches!(
            self,
            Self::GrowBottomLeft
                | Self::ShrinkBottomLeft
                | Self::GrowBottomRight
                | Self::ShrinkBottomRight
        )
    }
    pub fn is_slide(self) -> bool {
        matches!(
            self,
            Self::CoverLeft
                | Self::CoverRight
                | Self::CoverUp
                | Self::CoverDown
                | Self::RevealLeft
                | Self::RevealRight
                | Self::RevealUp
                | Self::RevealDown
        )
    }
    pub fn palette(self) -> Option<Palette> {
        match self {
            Self::FadeColor(main) => Some(Palette {
                main,
                ..Palette::ORANGE
            }),
            Self::SweepRight(p) | Self::SweepLeft(p) | Self::DiamondOpen(p) => Some(p),
            _ => None,
        }
    }
    pub fn with_palette(self, colors: Palette) -> Self {
        match self {
            Self::FadeColor(_) => Self::FadeColor(colors.main),
            Self::SweepRight(_) => Self::SweepRight(colors),
            Self::SweepLeft(_) => Self::SweepLeft(colors),
            Self::DiamondOpen(_) => Self::DiamondOpen(colors),
            _ => self,
        }
    }
    /// Include chosen sRGB values when reviewing a take or a portable playlist.
    pub fn description(self) -> String {
        let rgb = |[r, g, b]: [u8; 3]| format!("#{r:02X}{g:02X}{b:02X}");
        match self.palette() {
            Some(p) if matches!(self, Self::FadeColor(_)) => {
                format!("{} {}", self.label(), rgb(p.main))
            }
            Some(p) => format!("{} {} / {}", self.label(), rgb(p.main), rgb(p.accent)),
            None => self.label().to_owned(),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Cut => "直接切换",
            Self::Dissolve => "交叉淡化",
            Self::FadeBlack => "淡出到黑场",
            Self::WipeRight => "向右擦除",
            Self::WipeLeft => "向左擦除",
            Self::FadeWhite => "淡出到白场",
            Self::WipeUp => "向上擦除",
            Self::WipeDown => "向下擦除",
            Self::PushLeft => "向左推移",
            Self::PushRight => "向右推移",
            Self::PushUp => "向上推移",
            Self::PushDown => "向下推移",
            Self::SplitOpen => "从中间展开",
            Self::SplitClose => "向中间合拢",
            Self::IrisOpen => "圆形展开",
            Self::IrisClose => "圆形收拢",
            Self::FadeColor(_) => "自选色淡变",
            Self::SweepRight(_) => "斜带向右",
            Self::SweepLeft(_) => "斜带向左",
            Self::DiamondOpen(_) => "彩边菱形展开",
            Self::CoverLeft => "向左覆盖",
            Self::CoverRight => "向右覆盖",
            Self::CoverUp => "向上覆盖",
            Self::CoverDown => "向下覆盖",
            Self::RevealLeft => "向左移出",
            Self::RevealRight => "向右移出",
            Self::RevealUp => "向上移出",
            Self::RevealDown => "向下移出",
            Self::GrowBottomLeft => "从左下放大",
            Self::ShrinkBottomLeft => "向左下缩小",
            Self::GrowBottomRight => "从右下放大",
            Self::ShrinkBottomRight => "向右下缩小",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    pub effect: Effect,
    pub duration_ms: u16,
}
impl Transition {
    pub const MIN_MS: u16 = 120;
    pub const MAX_MS: u16 = 2000;
    pub const STEP_MS: u16 = 40;
    pub fn validate(self) -> Result<(), &'static str> {
        match self.effect {
            Effect::Cut if self.duration_ms == 0 => Ok(()),
            Effect::Cut => Err("direct cut must have zero duration"),
            _ if (Self::MIN_MS..=Self::MAX_MS).contains(&self.duration_ms)
                && self.duration_ms.is_multiple_of(Self::STEP_MS) =>
            {
                Ok(())
            }
            _ => Err("invalid transition duration"),
        }
    }
    pub fn samples(self) -> u64 {
        u64::from(self.duration_ms) * 48
    }
    /// Linear crossfade at sample resolution, so a shared signal has unity gain.
    /// Microphone, loopback and host voice are added only after this operation.
    pub fn mix(self, elapsed: u64, old: &[i32], next: &mut [i32]) {
        let duration = self.samples();
        if elapsed >= duration {
            return;
        }
        for (i, (a, b)) in old.iter().zip(next).enumerate() {
            let t = elapsed + i as u64;
            if t >= duration {
                break;
            }
            let v = i64::from(*a) * (duration - t) as i64 + i64::from(*b) * t as i64;
            *b = (v / duration as i64) as i32;
        }
    }
    /// Both inputs are fully composited opaque RGBA8. A single scratch image
    /// can be reused for either canvas. The result replaces the incoming image.
    pub fn paint(self, elapsed: u64, width: usize, old: &[u8], next: &mut [u8]) {
        self.paint_at(elapsed, width, old, next, Default::default());
    }
    pub fn paint_at(
        self,
        elapsed: u64,
        width: usize,
        old: &[u8],
        next: &mut [u8],
        rate: crate::video::Rate,
    ) {
        let duration = self.samples();
        if elapsed >= duration {
            return;
        }
        assert_eq!(old.len(), next.len());
        if next.is_empty() {
            return;
        }
        assert!(width > 0 && next.len().is_multiple_of(width * 4));
        match self.effect {
            Effect::Cut => {}
            Effect::WipeRight | Effect::WipeLeft => {
                let edge = (width as u64 * elapsed / duration) as usize;
                let range = if self.effect == Effect::WipeRight {
                    edge * 4..width * 4
                } else {
                    0..(width - edge) * 4
                };
                for (a, b) in old
                    .chunks_exact(width * 4)
                    .zip(next.chunks_exact_mut(width * 4))
                {
                    b[range.clone()].copy_from_slice(&a[range.clone()]);
                }
            }
            Effect::Dissolve => {
                let gain = ((elapsed * 256 + duration / 2) / duration) as u16;
                for (a, b) in old.iter().zip(next) {
                    *b = ((u16::from(*a) * (256 - gain) + u16::from(*b) * gain + 128) >> 8) as u8;
                }
            }
            Effect::FadeBlack | Effect::FadeWhite | Effect::FadeColor(_) => {
                // An odd frame count (including the default 600 ms) would
                // otherwise place the solid frame between two actual output frames.
                let frame = rate.samples() as u64;
                let middle = (duration / 2).div_ceil(frame) * frame;
                let gain = if elapsed < middle {
                    next.copy_from_slice(old);
                    (middle - elapsed) * 256 / middle
                } else {
                    (elapsed - middle) * 256 / (duration - middle)
                } as u16;
                let color = match self.effect {
                    Effect::FadeColor(rgb) => rgb,
                    Effect::FadeWhite => [255; 3],
                    _ => [0; 3],
                };
                let base = color.map(|v| u16::from(v) * (256 - gain) + 128);
                for pixel in next.as_chunks_mut::<4>().0 {
                    for (channel, offset) in pixel[..3].iter_mut().zip(base) {
                        *channel = ((u16::from(*channel) * gain + offset) >> 8) as u8;
                    }
                }
            }
            effect => motion::paint(effect, elapsed, duration, width, old, next),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clocks_endpoints_and_alpha_are_exact_for_every_effect() {
        for effect in Effect::ALL {
            let tr = Transition {
                effect,
                duration_ms: if effect == Effect::Cut { 0 } else { 800 },
            };
            assert!(tr.validate().is_ok());
            let a = [200, 0, 40, 255].repeat(8);
            let b = [0, 180, 40, 255].repeat(8);
            let mut frame = b.clone();
            tr.paint(tr.samples(), 4, &a, &mut frame);
            assert_eq!(frame, b);
            tr.paint(0, 4, &a, &mut frame);
            if effect == Effect::Cut {
                assert_eq!(frame, b);
                continue;
            }
            assert_eq!(frame, a);
            let mut frame = b.clone();
            tr.paint(19200, 4, &a, &mut frame);
            let pixels = frame.as_chunks::<4>().0;
            for (i, &p) in pixels.iter().enumerate() {
                let expected = match effect {
                    Effect::Dissolve => [100, 90, 40, 255],
                    Effect::FadeBlack => [0, 0, 0, 255],
                    Effect::FadeWhite => [255; 4],
                    Effect::FadeColor([r, g, b]) => [r, g, b, 255],
                    // The independent coverage tests below include mixed boundary pixels.
                    Effect::SweepLeft(_) | Effect::SweepRight(_) | Effect::DiamondOpen(_) => {
                        assert_eq!(p[3], 255);
                        continue;
                    }
                    Effect::GrowBottomLeft if i >= 4 && i % 4 < 2 => [0, 180, 40, 255],
                    Effect::GrowBottomRight if i >= 4 && i % 4 >= 2 => [0, 180, 40, 255],
                    Effect::ShrinkBottomLeft if i < 4 || i % 4 >= 2 => [0, 180, 40, 255],
                    Effect::ShrinkBottomRight if i < 4 || i % 4 < 2 => [0, 180, 40, 255],
                    Effect::WipeRight
                    | Effect::PushRight
                    | Effect::CoverRight
                    | Effect::RevealRight
                        if i % 4 < 2 =>
                    {
                        [0, 180, 40, 255]
                    }
                    Effect::WipeLeft
                    | Effect::PushLeft
                    | Effect::CoverLeft
                    | Effect::RevealLeft
                        if i % 4 >= 2 =>
                    {
                        [0, 180, 40, 255]
                    }
                    Effect::WipeDown
                    | Effect::PushDown
                    | Effect::CoverDown
                    | Effect::RevealDown
                        if i < 4 =>
                    {
                        [0, 180, 40, 255]
                    }
                    Effect::WipeUp | Effect::PushUp | Effect::CoverUp | Effect::RevealUp
                        if i >= 4 =>
                    {
                        [0, 180, 40, 255]
                    }
                    Effect::SplitOpen | Effect::IrisOpen if (1..=2).contains(&(i % 4)) => {
                        [0, 180, 40, 255]
                    }
                    Effect::SplitClose | Effect::IrisClose if !(1..=2).contains(&(i % 4)) => {
                        [0, 180, 40, 255]
                    }
                    _ => [200, 0, 40, 255],
                };
                assert_eq!(p, expected);
            }
        }
    }
    #[test]
    fn every_black_transition_contains_one_black_frame_including_odd_lengths() {
        for count in 3..=50 {
            let spec = Transition {
                effect: Effect::FadeBlack,
                duration_ms: count * 40,
            };
            let mut black = 0;
            for n in 0..=count {
                let mut p = [255; 4];
                spec.paint(u64::from(n) * 1920, 1, &[255; 4], &mut p);
                if p == [0, 0, 0, 255] {
                    black += 1;
                }
            }
            assert_eq!(black, 1, "{spec:?}");
        }
    }

    #[test]
    fn linear_audio_never_doubles_and_has_no_steps_at_block_boundaries() {
        let tr = Transition {
            effect: Effect::Dissolve,
            duration_ms: 800,
        };
        let mut previous = -19201;
        for i in 0..20 {
            let mut next = [19200; 1920];
            tr.mix(i * 1920, &[-19200; 1920], &mut next);
            for sample in next {
                assert_eq!(sample, previous + 1);
                previous = sample;
            }
            let mut same = [i32::MIN; 1920];
            tr.mix(i * 1920, &[i32::MIN; 1920], &mut same);
            assert_eq!(same, [i32::MIN; 1920]);
        }
        assert_eq!(previous, 19199);
        for ms in [0, 80, 125, 2040, u16::MAX] {
            assert!(
                Transition {
                    duration_ms: ms,
                    ..tr
                }
                .validate()
                .is_err()
            );
        }
    }
}
