//! DXGI process budgets are not the same as dedicated VRAM. In particular
//! on a UMA adapter the local segment may use system memory.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Graphics {
    pub adapters: u32,
    pub local_bytes: u64,
    pub local_budget_bytes: u64,
    pub nonlocal_bytes: Option<u64>,
    pub nonlocal_budget_bytes: Option<u64>,
    /// At least one individual segment exceeded its own budget, even if
    /// the total usage across adapters was below the sum of the budgets.
    pub over_budget: bool,
}

impl Graphics {
    pub fn valid(self) -> bool {
        let exceeds_total = self.local_bytes > self.local_budget_bytes
            || self.nonlocal_bytes > self.nonlocal_budget_bytes;
        let may_exceed_individually = self.adapters > 1
            && (self.local_bytes > 0 || self.nonlocal_bytes.is_some_and(|n| n > 0));
        self.adapters > 0
            && (self.local_bytes > 0 || self.local_budget_bytes > 0)
            && self.nonlocal_bytes.is_some() == self.nonlocal_budget_bytes.is_some()
            && self
                .nonlocal_bytes
                .zip(self.nonlocal_budget_bytes)
                .is_none_or(|(n, b)| n > 0 || b > 0)
            && (self.over_budget == exceeds_total || (self.over_budget && may_exceed_individually))
    }
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GraphicsMinute {
    pub samples: u32,
    pub nonlocal_samples: u32,
    pub over_budget_samples: u32,
    pub peak_local_bytes: u64,
    pub peak_nonlocal_bytes: Option<u64>,
    pub latest: Option<Graphics>,
}

impl GraphicsMinute {
    pub(super) fn update(slot: &mut Option<Self>, sample: Option<Graphics>) {
        let Some(value) = sample.filter(|v| v.valid()) else {
            if let Some(m) = slot {
                m.latest = None;
            }
            return;
        };
        let m = slot.get_or_insert_with(Self::default);
        m.samples += 1;
        m.over_budget_samples += u32::from(value.over_budget);
        m.nonlocal_samples += u32::from(value.nonlocal_bytes.is_some());
        m.peak_local_bytes = m.peak_local_bytes.max(value.local_bytes);
        m.peak_nonlocal_bytes = m.peak_nonlocal_bytes.max(value.nonlocal_bytes);
        m.latest = Some(value);
    }
    pub fn valid(self, observations: u64) -> bool {
        self.samples > 0
            && u64::from(self.samples) <= observations
            && self.over_budget_samples <= self.samples
            && (self.over_budget_samples == 0
                || self.peak_local_bytes > 0
                || self.peak_nonlocal_bytes.is_some_and(|v| v > 0))
            && self.nonlocal_samples <= self.samples
            && (self.nonlocal_samples == 0) == self.peak_nonlocal_bytes.is_none()
            && self.latest.is_none_or(|g| {
                g.valid()
                    && g.local_bytes <= self.peak_local_bytes
                    && g.nonlocal_bytes <= self.peak_nonlocal_bytes
                    && (!g.over_budget || self.over_budget_samples > 0)
                    && (g.over_budget || self.over_budget_samples < self.samples)
                    && (g.nonlocal_bytes.is_some() || self.nonlocal_samples < self.samples)
            })
    }
}

#[test]
fn distinguish_zero_missing_and_budget_pressure_across_minutes() {
    let g = Graphics {
        adapters: 1,
        local_bytes: 0,
        local_budget_bytes: 4096,
        nonlocal_bytes: None,
        nonlocal_budget_bytes: None,
        over_budget: false,
    };
    let mut a = super::Accumulator::default();
    assert!(
        !Graphics {
            over_budget: true,
            ..g
        }
        .valid()
    );
    assert!(
        !Graphics {
            adapters: 2,
            over_budget: true,
            ..g
        }
        .valid()
    );
    let old = a.push(1, 1, None, None).unwrap();
    let v = serde_json::json!(old);
    assert!(v.get("graphics").is_none());
    assert_eq!(serde_json::from_value::<super::Minute>(v).unwrap(), old);
    let zero = a.with_graphics(10, 10, None, None, Some(g)).unwrap();
    assert_eq!(zero.graphics.unwrap().peak_local_bytes, 0);
    let large = Graphics {
        local_bytes: 5000,
        nonlocal_bytes: Some(0),
        nonlocal_budget_bytes: Some(10),
        over_budget: true,
        ..g
    };
    let pressure = a
        .with_graphics(5000, 5000, None, Some(8), Some(large))
        .unwrap();
    assert!(pressure.valid());
    assert_eq!(pressure.graphics.unwrap().samples, 2);
    let gone = a.push(60000, 60000, None, None).unwrap();
    assert!(gone.valid() && gone.graphics.unwrap().latest.is_none());
    assert_eq!(gone.graphics.unwrap().peak_nonlocal_bytes, Some(0));
    assert_eq!(gone.graphics.unwrap().over_budget_samples, 1);
    assert_eq!(gone.peak_dedicated_bytes, Some(8));
    assert!(a.push(60001, 60001, None, None).unwrap().graphics.is_none());
    assert!(
        !Graphics {
            over_budget: false,
            ..large
        }
        .valid()
    );
    assert!(
        !Graphics {
            nonlocal_bytes: Some(100),
            ..g
        }
        .valid()
    );
    assert!(
        !GraphicsMinute {
            samples: 0,
            ..pressure.graphics.unwrap()
        }
        .valid(2)
    );
    assert!(
        !GraphicsMinute {
            peak_local_bytes: 1,
            ..pressure.graphics.unwrap()
        }
        .valid(2)
    );
}
