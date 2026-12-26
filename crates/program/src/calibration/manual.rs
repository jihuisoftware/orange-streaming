//! Operator-marked events such as claps in a camera and microphone recording.
//! Keep these independent of the automatic calibration signal detector.
use super::{SECOND, median};
use serde::Serialize;

const MAX_MARKS: usize = 120;
pub const PER_MS: u64 = SECOND as u64 / 1000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Mark {
    pub video_sample: u64,
    pub audio_sample: u64,
}
impl Serialize for Mark {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut row = serializer.serialize_struct("Mark", 3)?;
        row.serialize_field("video_sample", &self.video_sample)?;
        row.serialize_field("audio_sample", &self.audio_sample)?;
        row.serialize_field("offset_ms", &self.offset_ms())?;
        row.end()
    }
}

impl Mark {
    pub fn offset_ms(self) -> f64 {
        let delta = i128::from(self.audio_sample) - i128::from(self.video_sample);
        delta as f64 / PER_MS as f64
    }
}
#[derive(Default)]
pub struct Marks(Vec<Mark>);

#[derive(Debug, Serialize)]
pub struct Summary<'a> {
    pub source: &'static str,
    pub sample_rate: u32,
    pub median_ms: f64,
    pub abs_p95_ms: f64,
    pub change_ms: Option<f64>,
    pub beyond_100ms: usize,
    pub marks: &'a [Mark],
}

impl Marks {
    pub fn insert(&mut self, mark: Mark) -> Result<(), &'static str> {
        let index = self
            .0
            .partition_point(|m| m.video_sample < mark.video_sample);
        if self
            .0
            .iter()
            .any(|m| m.audio_sample == mark.audio_sample && m.video_sample != mark.video_sample)
        {
            return Err("此声音已配对，请先移除原标记");
        }
        if self
            .0
            .get(index)
            .is_some_and(|m| m.video_sample == mark.video_sample)
        {
            self.0[index] = mark;
        } else {
            if self.0.len() >= MAX_MARKS {
                return Err("已记录 120 组，请先移除不需要的标记");
            }
            self.0.insert(index, mark);
        }
        Ok(())
    }
    pub fn remove(&mut self, video: u64) {
        self.0.retain(|m| m.video_sample != video);
    }
    pub fn summary(&self) -> Option<Summary<'_>> {
        if self.0.is_empty() {
            return None;
        }
        let offsets: Vec<_> = self.0.iter().map(|m| m.offset_ms()).collect();
        let mut absolute: Vec<_> = offsets.iter().map(|v| v.abs()).collect();
        absolute.sort_by(f64::total_cmp);
        let third = offsets.len() / 3;
        Some(Summary {
            source: "manual_recording_marks",
            sample_rate: SECOND as u32,
            median_ms: median(&offsets),
            abs_p95_ms: absolute[(absolute.len() * 95).div_ceil(100) - 1],
            beyond_100ms: absolute.iter().filter(|&&v| v > 100.).count(),
            change_ms: (third >= 3)
                .then(|| median(&offsets[offsets.len() - third..]) - median(&offsets[..third])),
            marks: &self.0,
        })
    }
}

/// A starting point for the operator, never an automatic measurement.
/// Look for a sharp rise after a quiet interval near the selected frame.
/// Ignore steady tones, noisy passages and the left edge of a truncated peak.
pub fn suggest_onset(peaks: &[u16], near: usize) -> Option<usize> {
    const QUIET: usize = 24;
    let maximum = *peaks.iter().max()?;
    if maximum < 256 {
        return None;
    }
    (QUIET..peaks.len())
        .filter(|&i| {
            let peak = peaks[i];
            peak >= maximum / 5 && peaks[i - QUIET..i].iter().all(|&p| p < peak / 4)
        })
        .min_by_key(|&i| i.abs_diff(near))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ms(picture: u64, sound: u64) -> Mark {
        Mark {
            video_sample: picture * PER_MS,
            audio_sample: sound * PER_MS,
        }
    }
    #[test]
    fn manual_offsets_keep_sign_and_do_not_reuse_a_sound() {
        let mut set = Marks::default();
        assert!(set.summary().is_none());
        set.insert(ms(3000, 2870)).unwrap();
        set.insert(ms(1000, 1210)).unwrap();
        set.insert(ms(2000, 1900)).unwrap();
        assert!(set.insert(ms(2100, 1900)).is_err());
        let s = set.summary().unwrap();
        assert_eq!(
            (s.median_ms, s.abs_p95_ms, s.beyond_100ms),
            (-100., 210., 2)
        );
        assert_eq!(s.marks[0].offset_ms(), 210.);
        assert_eq!(s.change_ms, None);
        set.insert(ms(1000, 1110)).unwrap();
        set.remove(3000 * PER_MS);
        let s = set.summary().unwrap();
        assert_eq!((s.marks.len(), s.median_ms, s.abs_p95_ms), (2, 5., 110.));
    }
    #[test]
    fn changing_phase_is_measured_in_timeline_order_and_bounded() {
        let mut set = Marks::default();
        for i in (0..9).rev() {
            let v = 90_000_000 + 3000 * i;
            set.insert(ms(v, v + 10 * i)).unwrap();
        }
        assert_eq!(set.summary().unwrap().change_ms, Some(60.));
        for i in 9..120 {
            set.insert(ms(i * 1000, i * 1000)).unwrap();
        }
        assert!(set.insert(ms(200_000, 200_000)).is_err());
        set.insert(ms(11000, 11001)).unwrap();
        assert_eq!(set.summary().unwrap().marks.len(), MAX_MARKS);
    }
    #[test]
    fn transient_requires_quiet_and_prefers_the_nearest_attack() {
        let mut peaks = vec![0; 2100];
        assert_eq!(suggest_onset(&peaks, 1000), None);
        peaks.fill(5000);
        assert_eq!(suggest_onset(&peaks, 1000), None);
        peaks.fill(75);
        peaks[500..515].fill(24000);
        peaks[1500..1540].fill(12000);
        peaks[940] = 1000;
        assert_eq!(suggest_onset(&peaks, 800), Some(500));
        assert_eq!(suggest_onset(&peaks, 1050), Some(1500));
        peaks[1490] = 8000;
        assert_eq!(suggest_onset(&peaks, 1501), Some(1490));
    }
}
