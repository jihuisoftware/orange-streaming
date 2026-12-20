//! Extract track properties from the actual decoder configuration, including
//! external RTMP sources with no metadata or with a cropped coded picture.
use super::Result;

const BAD: &str = "H.264 参数不完整或不支持";

struct Bits {
    data: Vec<u8>,
    at: usize,
}
impl Bits {
    fn take(&mut self, n: usize) -> Result<u32> {
        if n > 32 || self.at + n > self.data.len() * 8 {
            return Err(BAD);
        }
        let mut out = 0;
        for _ in 0..n {
            out = (out << 1) | u32::from((self.data[self.at / 8] >> (7 - self.at % 8)) & 1);
            self.at += 1;
        }
        Ok(out)
    }
    fn ue(&mut self) -> Result<u32> {
        let mut n = 0;
        while self.take(1)? == 0 {
            n += 1;
            if n > 30 {
                return Err(BAD);
            }
        }
        Ok((1 << n) - 1 + self.take(n)?)
    }
    fn scaling_list(&mut self, len: usize) -> Result<()> {
        let mut next = 8;
        for _ in 0..len {
            if next == 0 {
                break;
            }
            let k = self.ue()? as i32;
            let delta = if k % 2 == 0 { -(k / 2) } else { k / 2 + 1 };
            next = (next + delta).rem_euclid(256);
        }
        Ok(())
    }
}
fn dimensions(sps: &[u8]) -> Result<(u16, u16)> {
    if sps.first().is_none_or(|b| b & 31 != 7) {
        return Err(BAD);
    }
    let mut data = Vec::with_capacity(sps.len());
    let mut zeros = 0;
    for &byte in &sps[1..] {
        if zeros >= 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        data.push(byte);
    }
    let mut b = Bits { data, at: 0 };
    let profile = b.take(8)?;
    b.take(16)?;
    b.ue()?;
    let mut chroma = 1;
    if matches!(
        profile,
        100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135 | 144
    ) {
        chroma = b.ue()?;
        if chroma > 3 {
            return Err(BAD);
        }
        let planes = chroma == 3 && b.take(1)? != 0;
        b.ue()?;
        b.ue()?;
        b.take(1)?;
        if b.take(1)? != 0 {
            for i in 0..if chroma == 3 { 12 } else { 8 } {
                if b.take(1)? != 0 {
                    b.scaling_list(if i < 6 { 16 } else { 64 })?;
                }
            }
        }
        if planes {
            chroma = 0;
        }
    }
    b.ue()?;
    match b.ue()? {
        0 => {
            b.ue()?;
        }
        1 => {
            b.take(1)?;
            b.ue()?;
            b.ue()?;
            let n = b.ue()?;
            if n > 255 {
                return Err(BAD);
            }
            for _ in 0..n {
                b.ue()?;
            }
        }
        2 => {}
        _ => return Err(BAD),
    }
    b.ue()?;
    b.take(1)?;
    let blocks_w = u64::from(b.ue()?) + 1;
    let blocks_h = u64::from(b.ue()?) + 1;
    let factor = 2 - u64::from(b.take(1)?);
    if factor == 2 {
        b.take(1)?;
    }
    b.take(1)?;
    let (mut width, mut height) = (16 * blocks_w, 16 * blocks_h * factor);
    if b.take(1)? != 0 {
        let x = u64::from(b.ue()?) + u64::from(b.ue()?);
        let y = u64::from(b.ue()?) + u64::from(b.ue()?);
        width = width
            .checked_sub(x * if matches!(chroma, 1 | 2) { 2 } else { 1 })
            .ok_or(BAD)?;
        height = height
            .checked_sub(y * factor * if chroma == 1 { 2 } else { 1 })
            .ok_or(BAD)?;
    }
    if !(1..=16384).contains(&width) || !(1..=16384).contains(&height) {
        return Err(BAD);
    }
    Ok((width as u16, height as u16))
}
fn nal<'a>(data: &mut &'a [u8]) -> Result<&'a [u8]> {
    let len = u16::from_be_bytes(data.get(..2).ok_or(BAD)?.try_into().unwrap()) as usize;
    let unit = data.get(2..2 + len).ok_or(BAD)?;
    *data = &data[2 + len..];
    Ok(unit)
}

pub(super) struct Config<'a> {
    pub avcc: &'a [u8],
    pub asc: &'a [u8],
    pub width: u16,
    pub height: u16,
    pub nal_size: usize,
    pub rate: u32,
    pub channels: u16,
}
impl<'a> Config<'a> {
    pub fn read(video: &'a [u8], audio: &'a [u8]) -> Result<Self> {
        if !video.starts_with(&[0x17, 0]) || video.len() > 65536 {
            return Err(BAD);
        }
        let avcc = video.get(5..).ok_or(BAD)?;
        if avcc.len() < 10 || avcc[0] != 1 || avcc[4] & 3 == 2 {
            return Err(BAD);
        }
        let mut rest = &avcc[6..];
        let n = avcc[5] & 31;
        if n == 0 {
            return Err(BAD);
        }
        let (width, height) = dimensions(nal(&mut rest)?)?;
        for _ in 1..n {
            nal(&mut rest)?;
        }
        let (&pps, mut rest) = rest.split_first().ok_or(BAD)?;
        if pps == 0 {
            return Err(BAD);
        }
        for _ in 0..pps {
            if nal(&mut rest)?.first().is_none_or(|b| b & 31 != 8) {
                return Err(BAD);
            }
        }
        let error = "MP4 需要常用采样率的 AAC-LC 音频";
        if !(4..=66).contains(&audio.len()) || audio[0] >> 4 != 10 || audio[1] != 0 {
            return Err(error);
        }
        let asc = &audio[2..];
        let freq = usize::from(((asc[0] & 7) << 1) | (asc[1] >> 7));
        let rate = *[
            96000u32, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000,
            7350,
        ]
        .get(freq)
        .ok_or(error)?;
        let channels = u16::from((asc[1] >> 3) & 15);
        if asc[0] >> 3 != 2 || rate > 65535 || !(1..=2).contains(&channels) || asc[1] & 4 != 0 {
            return Err(error);
        }
        Ok(Self {
            avcc,
            asc,
            width,
            height,
            nal_size: usize::from((avcc[4] & 3) + 1),
            rate,
            channels,
        })
    }
}
