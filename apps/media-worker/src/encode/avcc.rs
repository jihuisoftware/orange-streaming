//! Convert length-delimited VideoToolbox output to the AVC framing used by
//! both the FLV publisher and the fragmented MP4 writer.
use super::{Message, Result};
use bytes::Bytes;

pub(super) fn config(sps: &[u8], pps: &[u8]) -> Result<Bytes> {
    if sps.len() < 4 || sps[0] & 0x9f != 7 || pps.len() < 2 || pps[0] & 0x9f != 8 {
        return Err("invalid AVC parameter sets".into());
    }
    let mut config = vec![0x17, 0, 0, 0, 0, 1, sps[1], sps[2], sps[3], 0xff, 0xe1];
    config.extend(u16::try_from(sps.len())?.to_be_bytes());
    config.extend(sps);
    config.push(1);
    config.extend(u16::try_from(pps.len())?.to_be_bytes());
    config.extend(pps);
    Ok(config.into())
}

pub(super) fn frame(mut data: &[u8], width: usize, clock: u64, force: bool) -> Result<Message> {
    if !matches!(width, 1 | 2 | 4) || data.len() > 32 * 1024 * 1024 {
        return Err("invalid AVC length field".into());
    }
    let mut out = Vec::with_capacity(5 + data.len());
    out.extend([0x27, 1, 0, 0, 0]);
    let mut has_slice = false;
    let mut idr = false;
    let mut nals = 0;
    while !data.is_empty() {
        nals += 1;
        if nals > 4096 || data.len() < width {
            return Err("truncated AVC length".into());
        }
        let mut size = [0; 4];
        size[4 - width..].copy_from_slice(&data[..width]);
        let n = u32::from_be_bytes(size) as usize;
        data = &data[width..];
        if n == 0 || n > data.len() || data[0] & 0x80 != 0 {
            return Err("invalid AVC sample".into());
        }
        match data[0] & 31 {
            1 => has_slice = true,
            5 => {
                has_slice = true;
                idr = true;
            }
            _ => {}
        }
        out.extend(size);
        out.extend(&data[..n]);
        data = &data[n..];
    }
    if !has_slice || (force && !idr) {
        return Err("missing requested H.264 picture".into());
    }
    if idr {
        out[0] = 0x17
    }
    Ok(Message::Video(
        (u128::from(clock) * 1000 / 48000) as u32,
        out.into(),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lengths_random_access_and_program_timestamps() {
        let header = config(&[103, 66, 192, 31, 1], &[104, 2]).unwrap();
        assert_eq!(
            header[..],
            [
                23, 0, 0, 0, 0, 1, 66, 192, 31, 255, 225, 0, 5, 103, 66, 192, 31, 1, 1, 0, 2, 104,
                2
            ]
        );
        for n in [1, 2, 4] {
            let mut input = vec![];
            for unit in [[6, 42], [101, 99]] {
                input.extend_from_slice(&2u32.to_be_bytes()[4 - n..]);
                input.extend(unit);
            }
            let Message::Video(1000, packet) = frame(&input, n, 48000, true).unwrap() else {
                panic!()
            };
            assert_eq!(
                packet[..],
                [0x17, 1, 0, 0, 0, 0, 0, 0, 2, 6, 42, 0, 0, 0, 2, 101, 99]
            );
        }
        let Message::Video(33, p) = frame(&[2, 65, 1], 1, 1600, false).unwrap() else {
            panic!()
        };
        assert_eq!(p[0], 0x27);
        assert!(frame(&[2, 65, 1], 1, 1600, true).is_err());
        for bytes in [&[][..], &[0], &[3, 1, 1], &[1, 0xff], &[1, 6]] {
            assert!(frame(bytes, 1, 0, false).is_err())
        }
    }
}
