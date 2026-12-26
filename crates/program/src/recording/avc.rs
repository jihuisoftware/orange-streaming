//! Shared checks for FLV AVC sequence headers and length-prefixed pictures.
//! Inspect boundaries and NAL types, never infer an IDR from the FLV tag.
type Result<T> = std::result::Result<T, &'static str>;
const BAD: &str = "H.264 参数不完整或不支持";
const INVALID: &str = "H.264 视频包无效";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format(usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    Idr,
    Dependent,
    Supplemental,
}

fn parameter<'a>(data: &mut &'a [u8], kind: u8) -> Result<&'a [u8]> {
    let length = usize::from(u16::from_be_bytes(
        data.get(..2).ok_or(BAD)?.try_into().unwrap(),
    ));
    let unit = data.get(2..2 + length).ok_or(BAD)?;
    if length < 2 || unit[0] & 0x9f != kind {
        return Err(BAD);
    }
    *data = &data[length + 2..];
    Ok(unit)
}

impl Format {
    /// The first SPS is also used by the MP4 writer for display dimensions.
    /// Optional extensions following the PPS list stay in the original header.
    pub fn read(video: &[u8]) -> Result<(Self, &[u8])> {
        if !video.starts_with(&[0x17, 0]) || video.len() > 65536 {
            return Err(BAD);
        }
        let avcc = video.get(5..).ok_or(BAD)?;
        if avcc.len() < 10 || avcc[0] != 1 || avcc[4] & 3 == 2 {
            return Err(BAD);
        }
        let count = avcc[5] & 31;
        if count == 0 {
            return Err(BAD);
        }
        let mut rest = &avcc[6..];
        let first = parameter(&mut rest, 7)?;
        if first.len() < 4 {
            return Err(BAD);
        }
        for _ in 1..count {
            parameter(&mut rest, 7)?;
        }
        let (&pps, mut rest) = rest.split_first().ok_or(BAD)?;
        if pps == 0 {
            return Err(BAD);
        }
        for _ in 0..pps {
            parameter(&mut rest, 8)?;
        }
        Ok((Self(usize::from((avcc[4] & 3) + 1)), first))
    }

    /// One AVC access unit, without the five-byte FLV prefix. Inspect the
    /// entire packet, including any data after the first IDR slice.
    pub fn picture(self, mut bytes: &[u8]) -> Result<Picture> {
        if bytes.is_empty() || bytes.len() > 2 * 1024 * 1024 {
            return Err(INVALID);
        }
        let mut result = Picture::Supplemental;
        while !bytes.is_empty() {
            let len = bytes
                .get(..self.0)
                .ok_or(INVALID)?
                .iter()
                .fold(0usize, |n, b| (n << 8) | usize::from(*b));
            bytes = &bytes[self.0..];
            if len == 0 || len > bytes.len() || bytes[0] & 0x80 != 0 {
                return Err(INVALID);
            }
            let unit = &bytes[..len];
            bytes = &bytes[len..];
            let kind = match unit[0] & 31 {
                1..=4 => Picture::Dependent,
                5 if unit[0] & 0x60 != 0 => Picture::Idr,
                0 | 5 | 24..=31 => return Err(INVALID),
                _ => continue,
            };
            if unit.len() < 2 || (result != Picture::Supplemental && result != kind) {
                return Err(INVALID);
            }
            result = kind;
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const HEADER: &[u8] = &[
        23, 0, 0, 0, 0, 1, 66, 0, 31, 255, 225, 0, 4, 103, 66, 0, 31, 1, 0, 2, 104, 128,
    ];
    #[test]
    fn avc_idr_uses_all_units_and_the_advertised_length_width() {
        for size in [1usize, 2, 4] {
            let mut header = HEADER.to_vec();
            header[9] = 0xfc | (size as u8 - 1);
            let (fmt, sps) = Format::read(&header).unwrap();
            assert_eq!(sps, &[103, 66, 0, 31]);
            let unit = |b: u8| [&2u32.to_be_bytes()[4 - size..], &[b, 128]].concat();
            let mut packet = [unit(9), unit(6)].concat();
            assert_eq!(fmt.picture(&packet), Ok(Picture::Supplemental));
            packet.extend(unit(0x65));
            packet.extend(unit(0x65));
            assert_eq!(fmt.picture(&packet), Ok(Picture::Idr));
            assert_eq!(fmt.picture(&unit(0x41)), Ok(Picture::Dependent));
            for bad in [vec![0], unit(0x05), unit(0xe5), unit(0x41)] {
                let mut invalid = packet.clone();
                invalid.extend(bad);
                assert!(fmt.picture(&invalid).is_err());
            }
            packet.pop();
            assert!(fmt.picture(&packet).is_err());
        }
    }

    #[test]
    fn avc_header_needs_sps_pps_and_complete_lengths() {
        for end in 0..HEADER.len() {
            assert!(Format::read(&HEADER[..end]).is_err());
        }
        for (at, value) in [(9, 254), (10, 224), (13, 104), (17, 0), (20, 103)] {
            let mut header = HEADER.to_vec();
            header[at] = value;
            assert!(Format::read(&header).is_err());
        }
    }
}
