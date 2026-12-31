//! Colour balance in encoded RGB. The per-channel curves fix both endpoints
//! so a neutral reference can be corrected without clipping the highlights.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Balance {
    pub warmth: i16,
    pub tint: i16,
    /// 100 represents gamma 1.00.
    pub gamma: u16,
}

impl Default for Balance {
    fn default() -> Self {
        Self {
            warmth: 0,
            tint: 0,
            gamma: 100,
        }
    }
}

impl Balance {
    pub fn neutral(&self) -> bool {
        *self == Self::default()
    }
    pub(super) fn valid(self) -> bool {
        (-100..=100).contains(&self.warmth)
            && (-100..=100).contains(&self.tint)
            && (50..=200).contains(&self.gamma)
    }

    pub(super) fn tables(self) -> Option<Box<[[u8; 256]; 3]>> {
        if self.warmth == 0 && self.tint == 0 {
            return None;
        }
        let w = f64::from(self.warmth) / 100.;
        let t = f64::from(self.tint) / 300.;
        Some(Box::new([w + t, -2. * t, t - w].map(|stops| {
            let gain = stops.exp2();
            std::array::from_fn(|i| {
                let scaled = i as f64 * gain;
                (255. * scaled / (scaled + 255. - i as f64)).round() as u8
            })
        })))
    }

    /// Invert the channel curves for an operator-designated neutral patch.
    /// Repeated picks replace the two axes and preserve the selected gamma.
    pub(in crate::scene) fn from_reference(
        rgb: [f64; 3],
        gamma: u16,
    ) -> Result<Self, &'static str> {
        if !rgb.into_iter().all(|v| (16.0..=239.0).contains(&v)) {
            return Err("参考区域太暗或过亮，请选择中等亮度的灰色区域。");
        }
        let [r, g, b] = rgb.map(|v| (v / (255. - v)).log2());
        let value = Self {
            warmth: ((b - r) * 50.).round() as i16,
            tint: ((g - (r + b) / 2.) * 100.).round() as i16,
            gamma,
        };
        if !value.valid() {
            return Err("参考区域偏色过强，请重新选择灰白区域。");
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn white_balance_preserves_endpoints_and_order() {
        for warmth in [-100, -50, 0, 50, 100] {
            for tint in [-100, 0, 100] {
                let setting = Balance {
                    warmth,
                    tint,
                    ..Default::default()
                };
                let Some(tables) = setting.tables() else {
                    assert!(setting.neutral());
                    continue;
                };
                for row in tables.iter() {
                    assert_eq!((row[0], row[255]), (0, 255));
                    assert!(row.windows(2).all(|p| p[1] >= p[0]));
                }
            }
        }
    }
}
