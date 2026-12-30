//! Direct Core Video input. Each lease can have different plane pitches.
//! Only expose initialized, visible bytes to the shared conversion routines.
use super::{NV12, Result, check};
use objc2_core_video::*;
use orange_program::video::convert;

struct Plane {
    start: *mut u8,
    pitch: usize,
    width: usize,
    end: usize,
}

impl Plane {
    fn new(start: *mut u8, pitch: usize, width: usize, height: usize, size: usize) -> Result<Self> {
        let span = pitch.checked_mul(height).ok_or("invalid plane size")?;
        if start.is_null() || pitch < width || pitch > 65536 || span > size {
            return Err("invalid encoder row pitch".into());
        }
        Ok(Self {
            start,
            pitch,
            width,
            end: start
                .addr()
                .checked_add(span)
                .ok_or("invalid plane range")?,
        })
    }

    // SAFETY: caller holds an exclusive base-address lock, row is in bounds,
    // and no other live row slice overlaps this range.
    unsafe fn row(&self, index: usize) -> *mut [u8] {
        unsafe {
            let start = self.start.add(index * self.pitch);
            start.write_bytes(0, self.width);
            std::ptr::slice_from_raw_parts_mut(start, self.width)
        }
    }
}

// SAFETY: one exclusive, locked Core Video buffer of the requested size.
// Validate both independent planes before writing either one.
unsafe fn write(
    buffer: &CVPixelBuffer,
    format: u32,
    w: usize,
    h: usize,
    rgba: &[u8],
) -> Result<()> {
    let size = CVPixelBufferGetDataSize(buffer);
    if format == NV12 {
        if !CVPixelBufferIsPlanar(buffer) || CVPixelBufferGetPlaneCount(buffer) != 2 {
            return Err("expected two NV12 planes".into());
        }
        let plane = |i: usize| -> Result<Plane> {
            if CVPixelBufferGetWidthOfPlane(buffer, i) != w >> i
                || CVPixelBufferGetHeightOfPlane(buffer, i) != h >> i
            {
                return Err("invalid NV12 plane dimensions".into());
            }
            Plane::new(
                CVPixelBufferGetBaseAddressOfPlane(buffer, i).cast(),
                CVPixelBufferGetBytesPerRowOfPlane(buffer, i),
                w,
                h >> i,
                size,
            )
        };
        let y = plane(0)?;
        let uv = plane(1)?;
        if y.start.addr() < uv.end && uv.start.addr() < y.end {
            return Err("overlapping NV12 planes".into());
        }
        // SAFETY: two distinct luma rows for each chroma row, with
        // independent checked strides and disjoint planes.
        for (i, src) in rgba.chunks_exact(w * 8).enumerate() {
            unsafe {
                convert::nv12_pair(
                    src,
                    &mut *y.row(i * 2),
                    &mut *y.row(i * 2 + 1),
                    &mut *uv.row(i),
                )?;
            }
        }
    } else {
        if CVPixelBufferIsPlanar(buffer) {
            return Err("unexpected planar BGRA".into());
        }
        let packed = Plane::new(
            CVPixelBufferGetBaseAddress(buffer).cast(),
            CVPixelBufferGetBytesPerRow(buffer),
            4 * w,
            h,
            size,
        )?;
        for (i, row) in rgba.chunks_exact(w * 4).enumerate() {
            // SAFETY: each initialized row is borrowed for a single call.
            unsafe {
                convert::bgra_row(row, &mut *packed.row(i));
            }
        }
    }
    Ok(())
}

// SAFETY: called only on an exclusively held pool lease, before submission.
pub(super) unsafe fn fill(
    buffer: &CVPixelBuffer,
    format: u32,
    w: usize,
    h: usize,
    rgba: &[u8],
) -> Result<()> {
    if CVPixelBufferGetWidth(buffer) != w
        || CVPixelBufferGetHeight(buffer) != h
        || CVPixelBufferGetPixelFormatType(buffer) != format
        || w == 0
        || h == 0
        || !w.is_multiple_of(2)
        || !h.is_multiple_of(2)
        || w > 1920
        || h > 1920
        || rgba.len() != w * h * 4
    {
        return Err("invalid encoder source buffer layout".into());
    }
    let flags = CVPixelBufferLockFlags::empty();
    // SAFETY: the buffer is locked for CPU writes. Unlock on every error
    // before returning the lease or calling the compression session.
    unsafe {
        if format == NV12 {
            buffer.set_attachment(
                kCVImageBufferYCbCrMatrixKey,
                kCVImageBufferYCbCrMatrix_ITU_R_601_4,
                CVAttachmentMode::ShouldPropagate,
            );
        }
        check(CVPixelBufferLockBaseAddress(buffer, flags), "锁定视频画面")?;
        let result = write(buffer, format, w, h, rgba);
        check(
            CVPixelBufferUnlockBaseAddress(buffer, flags),
            "释放视频画面",
        )?;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_core_foundation::CFRetained;
    use std::ptr::{self, NonNull};

    #[test]
    fn core_video_biplanar_and_packed_leases_match_the_same_source() {
        // The widths deliberately disagree with typical row alignment.
        for (w, h) in [(318usize, 180usize), (180, 318)] {
            let rgba = (0..w * h * 4)
                .map(|i| (i * 13 + i / 23) as u8)
                .collect::<Vec<_>>();
            let mut expected = vec![0; w * h * 3 / 2];
            convert::nv12(&rgba, w, h, &mut expected).unwrap();
            for format in [NV12, kCVPixelFormatType_32BGRA] {
                let mut raw = ptr::null_mut();
                // SAFETY: an owned test buffer is written and then locked
                // for readback. Only initialized bytes are compared.
                unsafe {
                    assert_eq!(
                        CVPixelBufferCreate(None, w, h, format, None, NonNull::from(&mut raw)),
                        0
                    );
                    let buffer = CFRetained::from_raw(NonNull::new(raw).unwrap());
                    assert!(fill(&buffer, format, w, h, &rgba[..rgba.len() - 1]).is_err());
                    fill(&buffer, format, w, h, &rgba).unwrap();
                    let flags = CVPixelBufferLockFlags::empty();
                    assert_eq!(CVPixelBufferLockBaseAddress(&buffer, flags), 0);
                    if format == NV12 {
                        for (plane, reference) in [(0, &expected[..w * h]), (1, &expected[w * h..])]
                        {
                            let start =
                                CVPixelBufferGetBaseAddressOfPlane(&buffer, plane).cast::<u8>();
                            let stride = CVPixelBufferGetBytesPerRowOfPlane(&buffer, plane);
                            for (i, row) in reference.chunks_exact(w).enumerate() {
                                assert_eq!(
                                    std::slice::from_raw_parts(start.add(i * stride), w),
                                    row
                                );
                            }
                        }
                    } else {
                        let start = CVPixelBufferGetBaseAddress(&buffer).cast::<u8>();
                        let stride = CVPixelBufferGetBytesPerRow(&buffer);
                        for (i, row) in rgba.chunks_exact(4 * w).enumerate() {
                            let actual = std::slice::from_raw_parts(start.add(i * stride), 4 * w);
                            for (&p, q) in
                                actual.as_chunks::<4>().0.iter().zip(row.as_chunks::<4>().0)
                            {
                                assert_eq!(p, [q[2], q[1], q[0], 255]);
                            }
                        }
                    }
                    assert_eq!(CVPixelBufferUnlockBaseAddress(&buffer, flags), 0);
                }
            }
        }
    }
}
