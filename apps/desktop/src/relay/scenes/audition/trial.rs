//! An explicit, short take of the recording bus. Keep samples in RAM until
//! the operator picks a new file. Missing programme ticks remain silent.
use orange_program::monitor_feed::{RATE, SAMPLES};
use std::{
    io::{self, Write},
    path::Path,
};

const LIMIT: usize = 10 * RATE as usize;
#[derive(Default)]
pub(super) struct Trial {
    pub running: bool,
    pub gaps: usize,
    start: u64,
    pub pcm: Vec<i16>,
    pub saved: bool,
}
impl Trial {
    pub fn start(&mut self, clock: u64) {
        *self = Self {
            running: true,
            start: clock.div_ceil(SAMPLES as u64),
            pcm: Vec::with_capacity(LIMIT),
            ..Default::default()
        };
    }
    pub fn push(&mut self, tick: u64, pcm: &[i16; SAMPLES]) {
        if !self.running || tick < self.start {
            return;
        }
        let at = (tick - self.start).min((LIMIT / SAMPLES) as u64) as usize * SAMPLES;
        if at < self.pcm.len() {
            return;
        }
        if at > self.pcm.len() {
            self.gaps += (at - self.pcm.len()) / SAMPLES;
            self.pcm.resize(at, 0);
        }
        if at < LIMIT {
            self.pcm.extend_from_slice(pcm)
        }
        if self.pcm.len() >= LIMIT {
            self.running = false;
        }
    }
    pub fn seconds(&self) -> f64 {
        self.pcm.len() as f64 / f64::from(RATE)
    }
    pub fn pending(&self) -> bool {
        self.running || (!self.pcm.is_empty() && !self.saved)
    }
    pub fn save(&mut self, path: &Path) -> io::Result<()> {
        if self.running || self.pcm.is_empty() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut tmp =
            tempfile::NamedTempFile::new_in(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        let bytes = (self.pcm.len() * 2) as u32;
        tmp.write_all(b"RIFF")?;
        tmp.write_all(&(36 + bytes).to_le_bytes())?;
        tmp.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0")?;
        tmp.write_all(&RATE.to_le_bytes())?;
        tmp.write_all(&(RATE * 2).to_le_bytes())?;
        tmp.write_all(b"\x02\0\x10\0data")?;
        tmp.write_all(&bytes.to_le_bytes())?;
        let mut out = io::BufWriter::new(tmp.as_file_mut());
        for sample in &self.pcm {
            out.write_all(&sample.to_le_bytes())?;
        }
        out.flush()?;
        drop(out);
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(path).map_err(|e| e.error)?;
        self.saved = true;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn take_starts_on_next_tick_preserves_time_and_will_not_overwrite() {
        let mut take = Trial::default();
        take.start(9 * SAMPLES as u64 + 1);
        for (tick, value) in [(9, 199), (10, 4), (10, 700), (13, -6), (12, 27)] {
            take.push(tick, &[value; SAMPLES]);
        }
        assert!(take.pending());
        assert_eq!(take.gaps, 2);
        assert_eq!(take.pcm.len(), 4 * SAMPLES);
        assert_eq!(take.pcm[0], 4);
        assert!(take.pcm[SAMPLES..3 * SAMPLES].iter().all(|v| *v == 0));
        assert_eq!(take.pcm[3 * SAMPLES], -6);
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("试录.wav");
        assert!(take.save(&file).is_err());
        for i in 14..300 {
            take.push(i, &[57; SAMPLES])
        }
        assert!(!take.running);
        assert_eq!(take.seconds(), 10.);
        take.save(&file).unwrap();
        assert!(!take.pending());
        let actual = std::fs::read(&file).unwrap();
        assert_eq!(actual.len(), 44 + LIMIT * 2);
        assert_eq!(&actual[44..46], &4i16.to_le_bytes());
        assert!(take.save(&file).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), actual);
    }
}
