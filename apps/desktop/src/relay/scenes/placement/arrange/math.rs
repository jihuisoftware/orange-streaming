//! All operations work in the scene's integer thousandths. Map both ends
//! of each interval so neighbouring layers keep a shared edge after scaling.
use super::{Edge, Rect, SCALE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Member {
    pub id: u32,
    pub bounds: Rect,
}

pub(super) fn envelope(items: &[Member]) -> Option<Rect> {
    items.iter().map(|v| v.bounds).reduce(|a, b| {
        let x = a.x.min(b.x);
        let y = a.y.min(b.y);
        Rect {
            x,
            y,
            w: (a.x + a.w).max(b.x + b.w) - x,
            h: (a.y + a.h).max(b.y + b.h) - y,
        }
    })
}

pub(super) fn transform(items: &[Member], to: Rect) -> Result<Vec<Member>, &'static str> {
    let from = envelope(items).ok_or("请先选择图层")?;
    if u32::from(to.x) + u32::from(to.w) > u32::from(SCALE)
        || u32::from(to.y) + u32::from(to.h) > u32::from(SCALE)
    {
        return Err("选区超出画布");
    }
    let map = |p: u16, a: u16, b: u16, old: u16, new: u16| -> u16 {
        let d = u32::from(old);
        b + ((u32::from(p - a) * u32::from(new) + d / 2) / d) as u16
    };
    let horizontal = |x| map(x, from.x, to.x, from.w, to.w);
    let vertical = |y| map(y, from.y, to.y, from.h, to.h);
    items
        .iter()
        .map(|v| {
            let b = v.bounds;
            let x = horizontal(b.x);
            let y = vertical(b.y);
            let w = horizontal(b.x + b.w) - x;
            let h = vertical(b.y + b.h) - y;
            if w < 10 || h < 10 {
                return Err("缩放后有图层小于画布的 1%，请放大选区。");
            }
            Ok(Member {
                id: v.id,
                bounds: Rect { x, y, w, h },
            })
        })
        .collect()
}

#[derive(Clone, Copy)]
pub(super) enum Axis {
    X,
    Y,
}
impl Axis {
    fn span(self, b: Rect) -> (u16, u16) {
        match self {
            Self::X => (b.x, b.w),
            Self::Y => (b.y, b.h),
        }
    }
    fn set(self, item: &mut Member, start: u16) {
        match self {
            Self::X => item.bounds.x = start,
            Self::Y => item.bounds.y = start,
        }
    }
    pub fn align(self, items: &mut [Member], edge: Edge) {
        let Some(outer) = envelope(items) else {
            return;
        };
        let (start, width) = self.span(outer);
        for item in items {
            let (_, size) = self.span(item.bounds);
            let space = width - size;
            let shift = match edge {
                Edge::Start => 0,
                Edge::Middle => space / 2,
                Edge::End => space,
            };
            self.set(item, start + shift);
        }
    }
    pub fn distribute(self, items: &mut [Member]) -> Result<(), &'static str> {
        if items.len() < 3 {
            return Err("等距排列至少需要三个图层。");
        }
        let (start, width) = self.span(envelope(items).unwrap());
        let occupied: u32 = items.iter().map(|m| u32::from(self.span(m.bounds).1)).sum();
        let extra = u32::from(width)
            .checked_sub(occupied)
            .ok_or("选区放不下所有图层，请先增大图层间距。")?;
        let gaps = (items.len() - 1) as u32;
        // Sort references only. Preserve the actual layer stacking order.
        let mut order = items.iter_mut().collect::<Vec<_>>();
        order.sort_by_key(|m| {
            let (x, w) = self.span(m.bounds);
            (2 * x + w, m.id)
        });
        let mut cursor = start;
        for (n, item) in order.into_iter().enumerate() {
            let gap = (extra * n as u32 + gaps / 2) / gaps;
            self.set(item, cursor + gap as u16);
            cursor += self.span(item.bounds).1;
        }
        Ok(())
    }
}
