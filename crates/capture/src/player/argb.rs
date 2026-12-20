//! AVFoundation delivers top-down packed ARGB rows. The track's preferred
//! transform maps stored coordinates to display coordinates. Rebase translated
//! corners to (0, 0), then invert the two unit axes for each sampled pixel.
use super::Result;
use image::RgbaImage;
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(super) struct Orientation {
    transpose: bool,
    reverse_x: bool,
    reverse_y: bool,
}
impl Orientation {
    pub(super) fn new(coefficients: [f64; 4]) -> Result<Self> {
        let [a, b, c, d] = coefficients.map(|v| v.round() as i8);
        if coefficients
            .into_iter()
            .zip([a, b, c, d])
            .any(|(n, r)| !n.is_finite() || (n - f64::from(r)).abs() > 0.0001)
            || !matches!(
                (a, b, c, d),
                (-1 | 1, 0, 0, -1 | 1) | (0, -1 | 1, -1 | 1, 0)
            )
        {
            return Err("视频包含不支持的缩放或斜切，请先转换为标准画面");
        }
        Ok(Self {
            transpose: a == 0,
            reverse_x: a < 0 || b < 0,
            reverse_y: c < 0 || d < 0,
        })
    }
    pub(super) fn render(
        self,
        src: &[u8],
        w: usize,
        h: usize,
        pitch: usize,
        edge: u32,
    ) -> Result<Arc<RgbaImage>> {
        if w == 0 || h == 0 || w > 4096 || h > 4096 || w * h > 4096 * 2160 || edge == 0 {
            return Err("视频尺寸超出范围");
        }
        if pitch < w * 4 || pitch > 65536 || (h - 1) * pitch + w * 4 > src.len() {
            return Err("视频帧行跨度不完整");
        }
        let (dw, dh) = if self.transpose { (h, w) } else { (w, h) };
        let scale = (f64::from(edge) / dw.max(dh) as f64).min(1.);
        let ow = ((dw as f64 * scale).round() as usize).max(1);
        let oh = ((dh as f64 * scale).round() as usize).max(1);
        let mut image = RgbaImage::new(ow as u32, oh as u32);
        for (y, line) in image.as_mut().chunks_exact_mut(ow * 4).enumerate() {
            let dy = y * dh / oh;
            for (x, dst) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let dx = x * dw / ow;
                let (sx, sy) = if self.transpose { (dy, dx) } else { (dx, dy) };
                let sx = if self.reverse_x { w - 1 - sx } else { sx };
                let sy = if self.reverse_y { h - 1 - sy } else { sy };
                let i = sy * pitch + 4 * sx;
                *dst = [src[i + 1], src[i + 2], src[i + 3], 255];
            }
        }
        Ok(Arc::new(image))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn phone_rotation_and_reflections_ignore_padding() {
        let row = |v: u8| [0, v, 50, 100];
        let data = [row(1), row(2), row(3), row(99), row(4), row(5), row(6)].concat();
        for (axes, expected) in [
            ([1, 0, 0, 1], [1, 2, 3, 4, 5, 6]),
            ([0, 1, -1, 0], [4, 1, 5, 2, 6, 3]),
            ([-1, 0, 0, -1], [6, 5, 4, 3, 2, 1]),
            ([0, -1, 1, 0], [3, 6, 2, 5, 1, 4]),
            ([1, 0, 0, -1], [4, 5, 6, 1, 2, 3]),
            ([-1, 0, 0, 1], [3, 2, 1, 6, 5, 4]),
            ([0, 1, 1, 0], [1, 4, 2, 5, 3, 6]),
            ([0, -1, -1, 0], [6, 3, 5, 2, 4, 1]),
        ] {
            let transform = Orientation::new(axes.map(f64::from)).unwrap();
            let image = transform.render(&data, 3, 2, 16, 1280).unwrap();
            assert_eq!(
                image.dimensions(),
                if axes[0] == 0 { (2, 3) } else { (3, 2) }
            );
            for (p, v) in image.pixels().zip(expected) {
                assert_eq!(p.0, [v, 50, 100, 255]);
            }
        }
    }
    #[test]
    fn bound_decode_dimensions_before_sampling() {
        let t = Orientation::new([0., 1., -1., 0.]).unwrap();
        let data = vec![0; 400 * 200 * 4];
        assert_eq!(
            t.render(&data, 400, 200, 1600, 160).unwrap().dimensions(),
            (80, 160)
        );
        assert!(t.render(&data, 400, 200, 1599, 160).is_err());
        assert!(t.render(&data[1..], 400, 200, 1600, 160).is_err());
        assert!(t.render(&data, usize::MAX, 2, 1600, 160).is_err());
        assert!(Orientation::new([0., 1., 1., 1.]).is_err());
        assert!(Orientation::new([f64::NAN, 1., 1., 0.]).is_err());
    }
}
