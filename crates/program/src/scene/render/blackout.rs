use super::{Draw, Surface};
use crate::scene::{
    MAX_LAYERS, Rect, SCALE,
    privacy::{MAX_MASKS, View},
};

// Each rectangle owns one bit in the two sampling axes. A pixel is
// excluded if the two words intersect. The cost of the inner loop is
// independent of the number of regions, including duplicate sources.
const _: () = assert!(MAX_LAYERS * MAX_MASKS <= u128::BITS as usize);
pub(super) struct Coverage {
    regions: Vec<Rect>,
    columns: Vec<u128>,
    rows: Vec<u128>,
}

impl Coverage {
    pub fn new(regions: Vec<Rect>) -> Option<Box<Self>> {
        (!regions.is_empty()).then(|| {
            Box::new(Self {
                regions,
                columns: vec![],
                rows: vec![],
            })
        })
    }
    pub fn rebuild(
        &mut self,
        columns: &[usize],
        rows: &[usize],
        swapped: bool,
        [width, height]: [usize; 2],
    ) {
        // Cover every decoded pixel touched by the requested interval,
        // plus one source pixel around it to absorb edge rounding.
        let range = |start: u16, size: u16, len: usize| {
            let lo = usize::from(start) * len / usize::from(SCALE);
            let hi = (usize::from(start + size) * len).div_ceil(usize::from(SCALE));
            lo.saturating_sub(1)..(hi + 1).min(len)
        };
        self.columns.clear();
        self.columns.resize(columns.len(), 0);
        self.rows.clear();
        self.rows.resize(rows.len(), 0);
        for (i, r) in self.regions.iter().enumerate() {
            let x = range(r.x, r.w, width);
            let y = range(r.y, r.h, height);
            let (cols, lines) = if swapped { (y, x) } else { (x, y) };
            let bit = 1u128 << i;
            for (m, &coordinate) in self.columns.iter_mut().zip(columns) {
                // Rotated columns are stored as source row byte-independent
                // pixel offsets in the compositor's lookup table.
                if cols.contains(&if swapped {
                    coordinate / width
                } else {
                    coordinate
                }) {
                    *m |= bit;
                }
            }
            for (m, &coordinate) in self.rows.iter_mut().zip(rows) {
                if lines.contains(&coordinate) {
                    *m |= bit;
                }
            }
        }
    }

    pub fn line(&self, y: usize) -> Option<(u128, &[u128])> {
        let bits = self.rows[y];
        (bits != 0).then_some((bits, &self.columns))
    }
}

impl Draw {
    pub(super) fn remap_masks(&mut self, source: [usize; 2]) {
        if let Some(coverage) = &mut self.coverage {
            coverage.rebuild(
                &self.columns,
                &self.rows,
                self.effects.rotation.swaps(),
                source,
            );
        }
    }
}

impl super::Compositor {
    pub fn mask_view(&self, id: u32) -> Option<View> {
        let layer = self.layers.iter().find(|l| l.maskable == Some(id))?;
        if layer.slides.is_some() && layer.opacity == 0 {
            return None;
        }
        let Surface::Bitmap(frame) = &layer.surface else {
            return None;
        };
        Some(View {
            left: layer.left,
            top: layer.top,
            width: layer.columns.len(),
            height: layer.rows.len(),
            source: [frame.width() as usize, frame.height() as usize],
            crop: layer.layout.crop,
            rotation: layer.effects.rotation,
            mirror: layer.effects.mirror,
            flip: layer.effects.flip,
        })
    }
}
