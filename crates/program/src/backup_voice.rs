//! A single operator-approved voice clip. WAV parsing and downmix happen
//! on the desktop. The worker accepts only bounded, normalized mono PCM.
use serde::{Deserialize, Serialize};

pub const RATE: usize = 48000;
pub const MAX_SAMPLES: usize = 15 * RATE;
pub const MAX_FILE: usize = 3 * 1024 * 1024;
pub const MAX_COMMAND: usize = MAX_SAMPLES * 2 / 3 * 4 + 2048;
const INVALID: &str = "请使用 16 位 PCM WAV，单声道或双声道，采样率 8–48 kHz。";
const LENGTH: &str = "备用录音需要 0.25–15 秒，原文件不超过 3 MiB。";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Operator,
    Synthesis,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub reason: Reason,
    pub generation: u64,
    pub samples: usize,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub revision: u64,
    pub generation: u64,
    pub samples: usize,
    pub automatic: bool,
    pub busy: bool,
    pub last: Option<Receipt>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub expected: u64,
    pub generation: u64,
    pub gate: u64,
    pub host: u64,
    pub action: Action,
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Arm {
        approved: bool,
        automatic: bool,
        pcm: String,
    },
    Clear,
    Play,
}

pub fn validate(pcm: &[i16]) -> Result<u16, &'static str> {
    if !(RATE / 4..=MAX_SAMPLES).contains(&pcm.len()) {
        return Err(LENGTH);
    }
    let peak = pcm
        .iter()
        .map(|s| s.unsigned_abs())
        .max()
        .unwrap_or_default();
    if peak < 64 {
        return Err("备用录音没有足够响亮的声音，请更换文件。");
    }
    Ok(peak)
}

/// Read RIFF chunks without trusting declared lengths or allocating from
/// the header. Keep only sample bytes. Metadata never enters a control request.
pub fn wave(raw: &[u8]) -> Result<Vec<i16>, &'static str> {
    let word = |v: &[u8]| u16::from_le_bytes([v[0], v[1]]);
    let dword = |v: &[u8]| u32::from_le_bytes([v[0], v[1], v[2], v[3]]) as usize;
    if raw.len() > MAX_FILE {
        return Err(LENGTH);
    }
    if raw.len() < 12
        || &raw[..4] != b"RIFF"
        || &raw[8..12] != b"WAVE"
        || dword(&raw[4..]) != raw.len() - 8
    {
        return Err(INVALID);
    }
    let mut chunks = &raw[12..];
    let (mut fmt, mut data) = (None, None);
    while !chunks.is_empty() {
        let header = chunks.get(..8).ok_or(INVALID)?;
        let n = dword(&header[4..]);
        chunks = &chunks[8..];
        let payload = chunks.get(..n).ok_or(INVALID)?;
        match &header[..4] {
            b"fmt " if fmt.is_none() && n >= 16 => fmt = Some(payload),
            b"data" if data.is_none() => data = Some(payload),
            b"fmt " | b"data" => return Err(INVALID),
            _ => {}
        }
        chunks = chunks.get(n + (n % 2)..).ok_or(INVALID)?;
    }
    let f = fmt.ok_or(INVALID)?;
    let bytes = data.ok_or(INVALID)?;
    let channels = word(&f[2..]) as usize;
    let hz = dword(&f[4..]);
    if word(f) != 1
        || !(1..=2).contains(&channels)
        || !(8000..=RATE).contains(&hz)
        || word(&f[14..]) != 16
        || word(&f[12..]) as usize != channels * 2
        || dword(&f[8..]) != hz * channels * 2
        || !bytes.len().is_multiple_of(channels * 2)
    {
        return Err(INVALID);
    }
    let samples = bytes.len() / (2 * channels);
    if samples * 4 < hz || samples > hz * 15 {
        return Err(LENGTH);
    }
    let mono = |i: usize| {
        let p = &bytes[i * channels * 2..];
        let left = word(p) as i16 as i64;
        if channels == 1 {
            left
        } else {
            (left + word(&p[2..]) as i16 as i64) / 2
        }
    };
    let mut pcm = Vec::with_capacity((samples * RATE).div_ceil(hz));
    for n in 0..(samples * RATE).div_ceil(hz) {
        let at = n * hz;
        let index = at / RATE;
        let fraction = (at % RATE) as i64;
        let a = mono(index);
        let b = mono((index + 1).min(samples - 1));
        pcm.push((a + (b - a) * fraction / RATE as i64) as i16);
    }
    validate(&pcm)?;
    Ok(pcm)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(hz: u32, stereo: bool, ms: u32) -> Vec<u8> {
        let channels = if stereo { 2u16 } else { 1 };
        let frames = hz * ms / 1000;
        let n = frames * 2 * u32::from(channels);
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((n + 36).to_le_bytes());
        bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0");
        bytes.extend(channels.to_le_bytes());
        bytes.extend(hz.to_le_bytes());
        bytes.extend((hz * 2 * u32::from(channels)).to_le_bytes());
        bytes.extend((channels * 2).to_le_bytes());
        bytes.extend(b"\x10\0data");
        bytes.extend(n.to_le_bytes());
        for _ in 0..frames {
            bytes.extend(4000i16.to_le_bytes());
            if stereo {
                bytes.extend((-1000i16).to_le_bytes());
            }
        }
        bytes
    }
    #[test]
    fn checked_pcm_and_integer_resampling_cover_both_limits() {
        for (hz, ms, stereo) in [
            (8000, 250, false),
            (24000, 1000, true),
            (44100, 1000, true),
            (48000, 15000, true),
        ] {
            let pcm = wave(&sample(hz, stereo, ms)).unwrap();
            assert_eq!(pcm.len(), ms as usize * 48);
            assert!(pcm.iter().all(|&v| v == if stereo { 1500 } else { 4000 }));
        }
    }
    #[test]
    fn malformed_silent_short_or_oversize_audio_never_becomes_a_backup() {
        let data = sample(48000, false, 500);
        for n in 0..46 {
            assert!(wave(&data[..n]).is_err());
        }
        for i in [0, 4, 8, 12, 16, 20, 22, 24, 28, 32, 34, 36, 40] {
            let mut broken = data.clone();
            broken[i] ^= 0xff;
            assert!(wave(&broken).is_err(), "offset {i}");
        }
        for value in [
            sample(16000, false, 240),
            sample(48000, false, 15001),
            vec![0; MAX_FILE + 1],
        ] {
            assert!(wave(&value).is_err());
        }
        let mut silent = data;
        silent[44..].fill(0);
        assert!(wave(&silent).is_err());
    }
}
