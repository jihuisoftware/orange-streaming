//! An opt-in offline ASR baseline built from generated audio. Never opens a capture device.
use orange_voice::recognition::{Prepared, RATE, resample, transcribe_prepared};
use std::time::Instant;

fn characters(text: &str) -> Vec<char> {
    text.chars().filter(|c| c.is_alphanumeric()).collect()
}

fn edits(reference: &[char], actual: &[char]) -> usize {
    let mut prev: Vec<usize> = (0..=actual.len()).collect();
    for (i, c) in reference.iter().enumerate() {
        let mut next = vec![i + 1; actual.len() + 1];
        for (j, d) in actual.iter().enumerate() {
            next[j + 1] = (prev[j] + usize::from(c != d))
                .min(next[j] + 1)
                .min(prev[j + 1] + 1);
        }
        prev = next;
    }
    prev[actual.len()]
}

#[test]
#[ignore = "30 synthetic Mandarin utterances; needs Windows Chinese voice and dictation engine"]
fn synthetic_mandarin_accuracy_and_latency() {
    exercise(false);
}

#[test]
#[ignore = "30 synthetic Mandarin utterances with a new inactive grammar for each gesture"]
fn synthetic_prepared_mandarin_accuracy_and_latency() {
    exercise(true);
}
fn exercise(prepared: bool) {
    let phrases = [
        "今天天气很好",
        "请介绍一下你自己",
        "我最喜欢的水果是苹果",
        "欢迎来到直播间",
        "现在是下午三点",
        "你的名字叫什么",
        "这个商品有几种颜色",
        "请把声音调小一点",
        "今天是星期五",
        "房间号码是一二三",
    ];
    let mut timings = Vec::new();
    let mut nonempty = 0;
    let mut conditions = [(0usize, 0usize); 3];
    for phrase in phrases {
        let source = orange_voice::programme_pcm(phrase, &|| false)
            .unwrap()
            .unwrap();
        let mono: Vec<_> = source.into_iter().map(|v| f32::from(v) / 32768.).collect();
        let base = resample(&mono, 48_000).unwrap();
        let rms =
            (base.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / base.len() as f64).sqrt();
        for (i, label) in ["clean", "quiet", "noise18dB"].into_iter().enumerate() {
            let mut rand = 73u32;
            let pcm: Vec<i16> = base
                .iter()
                .map(|&s| match i {
                    0 => s,
                    1 => s / 2,
                    _ => {
                        rand = rand.wrapping_mul(1664525).wrapping_add(1013904223);
                        let uniform = f64::from(rand) / f64::from(u32::MAX) * 2. - 1.;
                        (f64::from(s) + uniform * rms * 3f64.sqrt() / 10f64.powf(18. / 20.)).round()
                            as i16
                    }
                })
                .collect();
            let ready = prepared.then(|| Prepared::prepare().unwrap());
            let start = Instant::now();
            let result = transcribe_prepared(ready, &pcm, || false);
            let elapsed = start.elapsed().as_secs_f64() * 1000.;
            let (text, error) = match result {
                Ok(Some(t)) => (t, None),
                Ok(None) => (String::new(), Some("cancelled".into())),
                Err(e) => (String::new(), Some(e.to_string())),
            };
            let expected = characters(phrase);
            let distance = edits(&expected, &characters(&text));
            timings.push(elapsed);
            nonempty += usize::from(!text.is_empty());
            conditions[i].0 += distance;
            conditions[i].1 += expected.len();
            eprintln!(
                "{label}: {phrase} -> {text} | {:.0} ms | {distance} edits | {} samples @ {RATE} Hz | {}",
                elapsed,
                pcm.len(),
                error.unwrap_or_default()
            );
        }
    }
    timings.sort_by(f64::total_cmp);
    eprintln!(
        "30 synthetic samples prepared={prepared} ASR P50 {:.0} ms P95 {:.0} ms, {nonempty} non-empty",
        timings[14], timings[28]
    );
    for (label, (wrong, total)) in ["clean", "quiet", "noise18dB"].into_iter().zip(conditions) {
        eprintln!(
            "{label} CER {wrong}/{total} = {:.1}%",
            100. * wrong as f64 / total as f64
        );
    }
    assert_eq!(nonempty, 30);
}
