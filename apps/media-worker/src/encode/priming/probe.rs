//! Two isolated, non-periodic PCM markers for an in-memory AAC round trip.
//! A missing or ambiguous marker must never trigger a timestamp change.
const FIRST: usize = 2048;
const SECOND: usize = FIRST + 4096;
const WIDTH: usize = 128;
const MAX: usize = 4 * 1024;
const GUARD: usize = 32;
pub(crate) const LEN: usize = 12 * 1600;

pub(crate) fn signal() -> [i16; LEN] {
    let mut input = [0; LEN];
    let mut state = 17_u32;
    for at in [FIRST, SECOND] {
        for sample in &mut input[at..at + WIDTH] {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            *sample = if state >> 31 == 0 { 12000 } else { -12000 };
        }
    }
    input
}

fn locate(signal: &[i16], decoded: &[i16], at: usize) -> Option<i32> {
    let template = &signal[at..at + WIDTH];
    let span = decoded.get(at - GUARD..at + MAX + GUARD + WIDTH)?;
    let mut best = 0;
    let mut second = 0;
    let mut index = 0;
    for (i, window) in span.windows(WIDTH).enumerate() {
        // Score against signs so the sum fits in i32. Reject weak matches
        // and echoes instead of choosing a convenient packet boundary.
        let score = template
            .iter()
            .zip(window)
            .map(|(&x, &y)| if x > 0 { i32::from(y) } else { -i32::from(y) })
            .sum::<i32>();
        if score > best {
            second = best;
            best = score;
            index = i;
        } else {
            second = second.max(score);
        }
    }
    (best >= WIDTH as i32 * 3000 && 4 * best > 5 * second).then_some(index as i32 - GUARD as i32)
}

pub(crate) fn lag(decoded: &[i16]) -> Option<i32> {
    let input = signal();
    let first = locate(&input, decoded, FIRST)?;
    let second = locate(&input, decoded, SECOND)?;
    (first == second).then_some(first)
}

pub(crate) fn delay(decoded: &[i16]) -> Option<u32> {
    let n = lag(decoded)?;
    (0..=MAX as i32).contains(&n).then_some(n as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aac_probe_finds_subpacket_offsets_and_rejects_bad_measurements() {
        let input = signal();
        for n in [0, 1, 511, 1023, 1024, 1536, 2048, 2112, 4095, 4096] {
            let mut pcm = vec![0; n];
            pcm.extend(
                input
                    .iter()
                    .enumerate()
                    .map(|(i, &s)| s / 2 + (i % 120) as i16 - 60),
            );
            assert_eq!(delay(&pcm), Some(n as u32));
        }
        assert_eq!(delay(&input[1..]), None);
        assert_eq!(delay(&vec![0; LEN]), None);
        assert_eq!(delay(&input[..SECOND + WIDTH]), None);
        let mut broken = input;
        broken[SECOND..].rotate_right(1);
        assert_eq!(delay(&broken), None);
        let mut echo = input;
        echo.copy_within(FIRST..FIRST + WIDTH, FIRST + 512);
        assert_eq!(delay(&echo), None);
        let mut excess = vec![0; MAX + 1];
        excess.extend(input);
        assert_eq!(delay(&excess), None);
    }

    #[test]
    #[ignore = "independent FFmpeg AAC-LC encoder and decoder"]
    fn aac_probe_checks_a_real_codec_and_packet_aligned_correction() {
        use std::{
            io::Write,
            process::{Command, Stdio},
        };
        let path = std::path::PathBuf::from(std::env::var_os("FFMPEG_BIN").unwrap()).join(
            if cfg!(windows) {
                "ffmpeg.exe"
            } else {
                "ffmpeg"
            },
        );
        let run = |args: &[&str], bytes: &[u8]| {
            let mut child = Command::new(&path)
                .args(["-loglevel", "error", "-nostdin"])
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(bytes).unwrap();
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success());
            out.stdout
        };
        let encode = |prefix: usize| {
            let mut pcm = vec![0; prefix * 2];
            pcm.extend(signal().into_iter().flat_map(i16::to_le_bytes));
            run(
                &[
                    "-f", "s16le", "-ar", "48000", "-ac", "1", "-i", "pipe:0", "-c:a", "aac",
                    "-b:a", "96k", "-f", "adts", "pipe:1",
                ],
                &pcm,
            )
        };
        let decode = |aac: &[u8]| {
            run(&["-f", "aac", "-i", "pipe:0", "-f", "s16le", "pipe:1"], aac)
                .as_chunks::<2>()
                .0
                .iter()
                .map(|v| i16::from_le_bytes(*v))
                .collect::<Vec<_>>()
        };
        let raw = delay(&decode(&encode(0))).unwrap();
        let mut trim = crate::encode::priming::Priming::new(raw).unwrap();
        let framed = encode(trim.prefix());
        let mut remaining = framed.as_slice();
        while trim.discard() {
            assert_eq!(remaining[0], 255);
            let size = ((usize::from(remaining[3]) & 3) << 11)
                | (usize::from(remaining[4]) << 3)
                | (usize::from(remaining[5]) >> 5);
            remaining = &remaining[size..];
        }
        let residual = lag(&decode(remaining)).unwrap();
        eprintln!(
            "AAC test delay={raw} prefix={} corrected={residual}",
            trim.prefix()
        );
        assert_eq!(residual, 0);
    }
}
