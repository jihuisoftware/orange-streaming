//! Authenticated local monitor stream, version 1. All integers and PCM are little endian.
use std::io::{self, Read};
pub const VERSION: &str = "orange-monitor-pcm-jpeg/1";
pub const RATE: u32 = crate::signal::SAMPLE_RATE;
pub const SAMPLES: usize = 1920;
pub const MAX_JPEG: usize = 48 * 1024;
pub struct Block {
    pub sample: u64,
    pub captured_ms: u64,
    pub pcm: [i16; SAMPLES],
    pub jpeg: Vec<u8>,
}
pub fn encode(sample: u64, captured_ms: u64, pcm: &[i16; SAMPLES], jpeg: &[u8]) -> Vec<u8> {
    debug_assert!(jpeg.len() <= MAX_JPEG);
    let mut bytes = Vec::with_capacity(20 + SAMPLES * 2 + jpeg.len());
    bytes.extend(sample.to_le_bytes());
    bytes.extend(captured_ms.to_le_bytes());
    bytes.extend((jpeg.len() as u32).to_le_bytes());
    for s in pcm {
        bytes.extend(s.to_le_bytes());
    }
    bytes.extend(jpeg);
    bytes
}
impl Block {
    pub fn read(input: &mut impl Read) -> io::Result<Self> {
        let mut header = [0; 20];
        input.read_exact(&mut header)?;
        let sample = u64::from_le_bytes(header[..8].try_into().unwrap());
        let captured_ms = u64::from_le_bytes(header[8..16].try_into().unwrap());
        let length = u32::from_le_bytes(header[16..].try_into().unwrap()) as usize;
        if length > MAX_JPEG
            || !sample.is_multiple_of(SAMPLES as u64)
            || sample.checked_add(SAMPLES as u64).is_none()
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid local monitor block",
            ));
        }
        let mut raw = [0; SAMPLES * 2];
        input.read_exact(&mut raw)?;
        let pcm = std::array::from_fn(|i| i16::from_le_bytes([raw[2 * i], raw[2 * i + 1]]));
        let mut jpeg = vec![0; length];
        input.read_exact(&mut jpeg)?;
        Ok(Self {
            sample,
            captured_ms,
            pcm,
            jpeg,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn framed_stream_survives_short_reads_and_validates_lengths_before_allocating() {
        let mut pcm = [0; SAMPLES];
        pcm[0] = i16::MIN;
        pcm[SAMPLES - 1] = i16::MAX;
        let mut wire = encode(1920, 541, &pcm, &[1, 2, 3]);
        wire.extend(encode(3840, 581, &pcm, &[]));
        struct Short<'a>(&'a [u8]);
        impl Read for Short<'_> {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                let n = buf.len().min(7);
                self.0.read(&mut buf[..n])
            }
        }
        let mut input = Short(wire.as_slice());
        let a = Block::read(&mut input).unwrap();
        let b = Block::read(&mut input).unwrap();
        assert_eq!(
            (a.sample, a.captured_ms, a.pcm[0], a.pcm[SAMPLES - 1]),
            (1920, 541, i16::MIN, i16::MAX)
        );
        assert_eq!(a.jpeg, [1, 2, 3]);
        assert_eq!(b.sample, 3840);
        assert!(b.jpeg.is_empty() && input.0.is_empty());
        wire[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(
            Block::read(&mut &wire[..20]).err().unwrap().kind(),
            io::ErrorKind::InvalidData
        );
        assert!(Block::read(&mut &wire[..13]).is_err());
    }
}
