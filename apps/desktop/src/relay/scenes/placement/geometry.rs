//! Canvas-relative placement math. Store only thousandths in a scene. Use
//! screen points for the snap distance and for aspect-locked projection.
use super::{Rect, SCALE};
use eframe::egui::Vec2;

const MIN: i32 = 10;
const MAX: i32 = SCALE as i32;
const SNAP_POINTS: f32 = 6.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Edge {
    Start,
    Middle,
    End,
}
use Edge::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Grip(pub Edge, pub Edge);
pub(super) const MOVE: Grip = Grip(Middle, Middle);
pub(super) const HANDLES: [Grip; 8] = [
    Grip(Start, Start),
    Grip(End, Start),
    Grip(End, End),
    Grip(Start, End),
    Grip(Middle, Start),
    Grip(Middle, End),
    Grip(Start, Middle),
    Grip(End, Middle),
];

#[derive(Clone, Copy, Debug)]
struct Axis {
    start: i32,
    size: i32,
    edge: Edge,
    points: f32,
}

#[derive(Clone, Copy, Debug)]
struct Span(i32, i32);
impl Span {
    fn anchors(self) -> [i32; 3] {
        [self.0, self.0 + self.1 / 2, self.0 + self.1]
    }
}

impl Axis {
    fn limit(self) -> i32 {
        if self.edge == Start {
            self.start + self.size
        } else {
            MAX - self.start
        }
    }
    fn resized(self, size: i32) -> Span {
        let size = size.clamp(MIN, self.limit());
        let start = if self.edge == Start {
            self.start + self.size - size
        } else {
            self.start
        };
        Span(start, size)
    }
    fn apply(self, delta: i32, moving: bool) -> Span {
        if moving {
            return Span((self.start + delta).clamp(0, MAX - self.size), self.size);
        }
        match self.edge {
            Start => self.resized(self.size - delta),
            Middle => Span(self.start, self.size),
            End => self.resized(self.size + delta),
        }
    }
    fn corner(self, delta: f32) -> f32 {
        self.size as f32 + if self.edge == Start { -delta } else { delta }
    }
    fn scale(self, factor: f32) -> Span {
        self.resized((self.size as f32 * factor).round() as i32)
    }
    fn adjust(
        self,
        raw: Span,
        targets: impl Iterator<Item = Span>,
        moving: bool,
    ) -> (Span, Option<i32>) {
        if !moving && self.edge == Middle {
            return (raw, None);
        }
        let mut best = None;
        let mut distance = f32::INFINITY;
        for target in targets {
            for (i, anchor) in raw.anchors().into_iter().enumerate() {
                if !moving && i != if self.edge == Start { 0 } else { 2 } {
                    continue;
                }
                for (j, line) in target.anchors().into_iter().enumerate() {
                    if moving && (i == 1) != (j == 1) {
                        continue;
                    }
                    let gap = line - anchor;
                    let d = gap.abs() as f32 * self.points;
                    // Avoid a large shift on a very small portrait thumbnail.
                    if gap.abs() > 25 || d > SNAP_POINTS || d >= distance {
                        continue;
                    }
                    let snapped = if moving {
                        if raw.0 + gap < 0 || raw.0 + raw.1 + gap > MAX {
                            continue;
                        }
                        Span(raw.0 + gap, raw.1)
                    } else {
                        let size = if self.edge == Start {
                            raw.1 - gap
                        } else {
                            raw.1 + gap
                        };
                        if !(MIN..=self.limit()).contains(&size) {
                            continue;
                        }
                        self.resized(size)
                    };
                    distance = d;
                    best = Some((snapped, Some(line)));
                }
            }
        }
        best.unwrap_or((raw, None))
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Placement {
    pub bounds: Rect,
    pub guides: [Option<u16>; 2],
}

pub(super) fn solve(
    origin: Rect,
    grip: Grip,
    delta: Vec2,
    screen: Vec2,
    ratio: bool,
    targets: &[Rect],
) -> Placement {
    let axis = |start: u16, size: u16, edge, span: f32| Axis {
        start: start.into(),
        size: size.into(),
        edge,
        points: span.max(1.) / MAX as f32,
    };
    let x = axis(origin.x, origin.w, grip.0, screen.x);
    let y = axis(origin.y, origin.h, grip.1, screen.y);
    let dx = (delta.x / x.points).clamp(-2000., 2000.);
    let dy = (delta.y / y.points).clamp(-2000., 2000.);
    let moving = grip == MOVE;
    let proportional = ratio && grip.0 != Middle && grip.1 != Middle;
    let (a, b) = if proportional {
        // Project the pointer on the diagonal through the opposite corner.
        let w = x.size as f32 * x.points;
        let h = y.size as f32 * y.points;
        let scale = (w * x.corner(dx) * x.points + h * y.corner(dy) * y.points) / (w * w + h * h);
        let low = MIN as f32 / x.size.min(y.size) as f32;
        let high = (x.limit() as f32 / x.size as f32).min(y.limit() as f32 / y.size as f32);
        let scale = scale.clamp(low, high);
        (x.scale(scale), y.scale(scale))
    } else {
        (
            x.apply(dx.round() as i32, moving),
            y.apply(dy.round() as i32, moving),
        )
    };
    let (mut u, mut gx) = x.adjust(
        a,
        targets.iter().map(|r| Span(r.x.into(), r.w.into())),
        moving,
    );
    let (mut v, mut gy) = y.adjust(
        b,
        targets.iter().map(|r| Span(r.y.into(), r.h.into())),
        moving,
    );
    if proportional {
        // Use one common scale even when two guides compete. Discard a
        // candidate that would move the other edge too far or out of frame.
        let mut best = (a, b);
        let mut cost = f32::INFINITY;
        for (line, edge, size) in [(gx, x, u.1), (gy, y, v.1)] {
            if line.is_none() {
                continue;
            }
            let factor = size as f32 / edge.size as f32;
            if [x, y]
                .iter()
                .any(|ax| !(MIN..=ax.limit()).contains(&((ax.size as f32 * factor).round() as i32)))
            {
                continue;
            }
            let (p, q) = (x.scale(factor), y.scale(factor));
            let distance = ((p.1 - a.1) as f32 * x.points).hypot((q.1 - b.1) as f32 * y.points);
            if distance <= SNAP_POINTS && distance < cost {
                best = (p, q);
                cost = distance;
            }
        }
        if u.1 != best.0.1 {
            gx = None;
        }
        if v.1 != best.1.1 {
            gy = None;
        }
        (u, v) = best;
    }
    Placement {
        bounds: Rect {
            x: u.0 as u16,
            y: v.0 as u16,
            w: u.1 as u16,
            h: v.1 as u16,
        },
        guides: [gx.map(|n| n as u16), gy.map(|n| n as u16)],
    }
}

pub(super) fn frame(margin: u16) -> Rect {
    Rect {
        x: margin,
        y: margin,
        w: SCALE - 2 * margin,
        h: SCALE - 2 * margin,
    }
}

pub(super) fn align(bounds: &mut Rect, margin: u16, x: Option<Edge>, y: Option<Edge>) {
    let pos = |size: u16, edge| match edge {
        Start => margin.min(SCALE - size),
        Middle => (SCALE - size) / 2,
        End => (SCALE - size).saturating_sub(margin),
    };
    if let Some(edge) = x {
        bounds.x = pos(bounds.w, edge);
    }
    if let Some(edge) = y {
        bounds.y = pos(bounds.h, edge);
    }
}
