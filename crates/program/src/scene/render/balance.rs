//! White balance samples only a visible, opaque patch of the selected
//! layer. Use the same source coordinates and exclusion map as the renderer.
use super::{Compositor, Surface};
use crate::scene::effects::Balance;
#[cfg(test)]
mod tests;

const INVALID: &str = "请选择该层内完整可见、未遮挡且不透明的灰白区域。";

impl Compositor {
    /// The displayed draft includes operator-side credits. Sample no pixels
    /// from them, from letterboxing or from any clean comparison view.
    pub fn neutral_balance(
        &self,
        id: u32,
        [x, y]: [usize; 2],
        displayed: &[u8],
    ) -> Result<Balance, &'static str> {
        let i = self.layers.iter().position(|l| l.id == id).ok_or(INVALID)?;
        let layer = &self.layers[i];
        if displayed.len() != self.cache.len()
            || layer.opacity != 10_000
            || layer.live.is_some() && matches!(layer.surface, Surface::Colour(_))
            || x < 2
            || y < 2
            || x >= self.width.saturating_sub(2)
            || y >= self.height.saturating_sub(2)
        {
            return Err(INVALID);
        }
        let left = x - 2;
        let top = y - 2;
        if left < layer.left
            || top < layer.top
            || x + 2 >= layer.left + layer.columns.len()
            || y + 2 >= layer.top + layer.rows.len()
            || self.layers[i + 1..].iter().any(|l| {
                l.opacity != 0
                    && x + 2 >= l.left
                    && y + 2 >= l.top
                    && left < l.left + l.columns.len()
                    && top < l.top + l.rows.len()
            })
        {
            return Err(INVALID);
        }
        let mut sum = [0u32; 3];
        let mut low = [255u8; 3];
        let mut high = [0u8; 3];
        for row in top..=y + 2 {
            let dy = row - layer.top;
            let blocked = layer.coverage.as_ref().and_then(|v| v.line(dy));
            let src = layer.source_line(self.pattern.as_chunks::<4>().0, self.width, dy);
            for col in left..=x + 2 {
                let dx = col - layer.left;
                let depth = dx.min(layer.columns.len() - 1 - dx);
                if blocked.is_some_and(|(bits, cols)| cols[dx] & bits != 0)
                    || layer
                        .mask
                        .get(dy)
                        .is_some_and(|edge| edge.interior(depth) != 255)
                {
                    return Err(INVALID);
                }
                let raw = src[layer.columns[dx]];
                let pixel = layer.filter.as_ref().map_or(raw, |f| f.keyed(raw));
                let at = (row * self.width + col) * 4;
                let visible = layer.styled(src, blocked, dx, dy);
                if pixel[3] != 255
                    || self.cache[at..at + 4] != visible
                    || displayed[at..at + 4] != visible
                {
                    return Err(INVALID);
                }
                for k in 0..3 {
                    low[k] = low[k].min(pixel[k]);
                    high[k] = high[k].max(pixel[k]);
                    sum[k] += u32::from(pixel[k]);
                }
            }
        }
        if (0..3).any(|k| high[k] - low[k] > 24) {
            return Err("参考区域颜色不均匀，请避开文字和边缘。");
        }
        Balance::from_reference(sum.map(|n| f64::from(n) / 25.), layer.effects.balance.gamma)
    }
}
