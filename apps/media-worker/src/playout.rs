//! The programme lane owns its PCM cursor independently of the on-demand dialogue lane.
use crate::{
    encode::{FRAME_SAMPLES, RATE},
    monitor,
};
use orange_program::rundown::{AfterInsert, Kind, Rundown, Segment};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Control {
    Pause,
    Resume,
    Skip,
    Jump { index: usize },
}
enum Prepared {
    Audio(Vec<i16>),
    Failed(String),
}
struct Run {
    items: Vec<Segment>,
    looping: bool,
    repeat_from: usize,
    after: AfterInsert,
    index: Option<usize>,
    position: usize,
    clock: u64,
    epoch: u64,
    revision: u64,
    cycle: u64,
    armed: bool,
    paused: bool,
    hold: bool,
    override_active: Option<u64>,
    quit: bool,
    mouth: f32,
    cache: HashMap<usize, Prepared>,
    commands: VecDeque<(String, Control, u64)>,
}
impl Run {
    fn new(opening: &str, sheet: &Rundown) -> Self {
        let mut items = Vec::new();
        if !opening.trim().is_empty() {
            items.push(Segment {
                title: "房间开场词".into(),
                text: opening.into(),
                kind: Kind::Opening,
            });
        }
        let repeat_from = items.len();
        items.extend_from_slice(&sheet.items);
        let index = (!items.is_empty()).then_some(0);
        Self {
            items,
            looping: sheet.looping,
            repeat_from,
            after: sheet.after_insert,
            index,
            position: 0,
            clock: 0,
            epoch: 0,
            revision: 0,
            cycle: 1,
            armed: false,
            paused: false,
            hold: false,
            override_active: None,
            quit: false,
            mouth: 0.,
            cache: HashMap::new(),
            commands: VecDeque::new(),
        }
    }
    fn next(&self) -> Option<usize> {
        let i = self.index?;
        if i + 1 < self.items.len() {
            Some(i + 1)
        } else if self.looping && self.repeat_from < self.items.len() {
            Some(self.repeat_from)
        } else {
            None
        }
    }
    fn wants(&self, i: usize) -> bool {
        self.index == Some(i) || self.next() == Some(i)
    }
    fn seek(&mut self, index: Option<usize>) {
        self.index = index;
        self.position = 0;
        self.mouth = 0.;
        self.epoch += 1;
        self.revision += 1;
        let next = self.next();
        self.cache
            .retain(|i, _| Some(*i) == index || Some(*i) == next);
    }
    fn advance(&mut self) {
        let next = self.next();
        if next.is_some() && next <= self.index {
            self.cycle += 1;
        }
        self.seek(next);
    }
    fn set_override(&mut self, active: Option<u64>) -> bool {
        if active == self.override_active {
            return false;
        }
        let previous = self.override_active;
        self.override_active = active;
        self.mouth = 0.;
        self.revision += 1;
        if active.is_some() {
            self.hold = false;
            if previous.is_none() && self.after == AfterInsert::Next && self.position > 0 {
                self.advance();
            }
        }
        true
    }
    fn apply(&mut self, op: Control) -> Result<(), &'static str> {
        match op {
            Control::Pause => {
                self.paused = true;
                self.mouth = 0.;
            }
            Control::Resume => {
                self.paused = false;
                self.hold = false;
                if self.index.is_none() {
                    self.cycle = 1;
                    self.seek(Some(0));
                }
                if let Some(i) = self.index
                    && matches!(self.cache.get(&i), Some(Prepared::Failed(_)))
                {
                    self.cache.remove(&i);
                }
            }
            Control::Skip => {
                if self.index.is_none() {
                    return Err("programme completed");
                }
                self.advance();
            }
            Control::Jump { index } => {
                if index >= self.items.len() {
                    return Err("invalid programme segment");
                }
                self.seek(Some(index));
                self.hold = false;
            }
        }
        self.revision += 1;
        Ok(())
    }
    fn status(&self) -> &'static str {
        let Some(i) = self.index else {
            return "completed";
        };
        if matches!(self.cache.get(&i), Some(Prepared::Failed(_))) {
            return "failed";
        }
        if self.paused {
            return "paused";
        }
        if self.hold {
            return "held";
        }
        if self.override_active.is_some() {
            return "interrupted";
        }
        if !self.armed {
            return "waiting_output";
        }
        if self.cache.contains_key(&i) {
            "playing"
        } else {
            "preparing"
        }
    }
    fn note(&self, kind: &str) {
        monitor::report(
            json!({"script_event":{"kind":kind,"index":self.index,"cycle":self.cycle,"revision":self.revision,"cursor":self.position,"sample_48k":self.clock}}),
        );
    }
}

struct Shared {
    state: Mutex<Run>,
    changed: Condvar,
}
pub struct Player {
    shared: Arc<Shared>,
}
pub struct Block {
    pub caption: Option<crate::captions::Cue>,
    pub pcm: [i16; FRAME_SAMPLES],
    pub mouth: u8,
    epoch: u64,
    offset: usize,
    count: usize,
}
impl Player {
    pub fn new(
        opening: &str,
        sheet: &Rundown,
        voice: orange_program::presenter::Voice,
    ) -> Option<Self> {
        if sheet.items.is_empty() {
            return None;
        }
        let shared = Arc::new(Shared {
            state: Mutex::new(Run::new(opening, sheet)),
            changed: Condvar::new(),
        });
        let worker = Arc::clone(&shared);
        std::thread::spawn(move || prefetch(worker, voice));
        Some(Self { shared })
    }
    pub fn shutdown(&self) {
        self.shared.state.lock().expect("programme").quit = true;
        self.shared.changed.notify_all();
    }
    pub fn hold(&self) {
        let mut s = self.shared.state.lock().expect("programme");
        s.hold = true;
        s.mouth = 0.;
        s.revision += 1;
        s.note("held");
    }
    pub fn release_input_hold(&self) {
        let mut s = self.shared.state.lock().expect("programme");
        if s.hold {
            s.hold = false;
            s.revision += 1;
            s.note("awaiting_operator_review");
        }
    }
    pub fn command(&self, key: String, expected: u64, op: Control) -> Result<u64, &'static str> {
        let mut s = self.shared.state.lock().expect("programme");
        if key.is_empty() || key.len() > 96 {
            return Err("invalid request id");
        }
        if let Some((_, old, ack)) = s.commands.iter().find(|(k, _, _)| k == &key) {
            return if *old == op {
                Ok(*ack)
            } else {
                Err("request id conflict")
            };
        }
        if s.revision != expected {
            return Err("programme changed");
        }
        s.apply(op)?;
        let revision = s.revision;
        if s.commands.len() >= 128 {
            s.commands.pop_front();
        }
        s.commands.push_back((key, op, revision));
        s.note(match op {
            Control::Pause => "pause",
            Control::Resume => "resume",
            Control::Skip => "skip",
            Control::Jump { .. } => "jump",
        });
        self.shared.changed.notify_one();
        Ok(revision)
    }
    pub fn snapshot(&self) -> Value {
        let s = self.shared.state.lock().expect("programme");
        let prepared = s.index.and_then(|i| s.cache.get(&i));
        let total = match prepared {
            Some(Prepared::Audio(p)) => Some(p.len() as u64 * 1000 / RATE as u64),
            _ => None,
        };
        let error = match prepared {
            Some(Prepared::Failed(e)) => Some(e.as_str()),
            _ => None,
        };
        json!({"state":s.status(),"index":s.index,"cycle":s.cycle,"revision":s.revision,"looping":s.looping,"after_insert":s.after,
            "cursor_samples":s.position,"sample_48k":s.clock,"position_ms":s.position as u64*1000/RATE as u64,"total_ms":total,"error":error,
            "segments":s.items.iter().map(|i|json!({"title":i.title,"kind":i.kind})).collect::<Vec<_>>()})
    }
    pub fn block(
        &self,
        manual: Option<u64>,
        can_send: bool,
        sample: u64,
        captions: bool,
    ) -> Option<Block> {
        let mut s = self.shared.state.lock().expect("programme");
        s.clock = sample;
        if s.set_override(manual) {
            s.note(if manual.is_some() { "insert" } else { "return" });
            self.shared.changed.notify_one();
        }
        if can_send && !s.armed {
            s.armed = true;
            s.note("armed");
        }
        if manual.is_some() || !s.armed || s.paused || s.hold {
            return None;
        }
        let i = s.index?;
        let Some(Prepared::Audio(samples)) = s.cache.get(&i) else {
            return None;
        };
        let count = (samples.len() - s.position).min(FRAME_SAMPLES);
        let caption = captions.then(|| {
            let segment = &s.items[i];
            let title = if segment.kind == Kind::Product {
                segment.title.as_str()
            } else {
                ""
            };
            crate::captions::Cue::new(&segment.text, title, s.position + count / 2, samples.len())
        });
        let mut pcm = [0; FRAME_SAMPLES];
        pcm[..count].copy_from_slice(&samples[s.position..s.position + count]);
        let rms = (pcm
            .iter()
            .map(|&v| (f32::from(v) / 32768.).powi(2))
            .sum::<f32>()
            / FRAME_SAMPLES as f32)
            .sqrt();
        s.mouth = s.mouth * 0.25 + 0.75 * ((rms - 0.006) * 650.).clamp(0., 100.);
        Some(Block {
            caption,
            pcm,
            mouth: s.mouth.round() as u8,
            epoch: s.epoch,
            offset: s.position,
            count,
        })
    }
    pub fn encoded(&self, b: &Block) {
        let mut s = self.shared.state.lock().expect("programme");
        if b.epoch != s.epoch || b.offset != s.position {
            return;
        }
        let Some(i) = s.index else {
            return;
        };
        let Some(Prepared::Audio(samples)) = s.cache.get(&i) else {
            return;
        };
        let len = samples.len();
        if s.position == 0 {
            s.note("segment_started");
        }
        s.position += b.count;
        if s.position >= len {
            s.note("segment_finished");
            s.advance();
            if s.index.is_none() {
                s.note("completed");
            }
            self.shared.changed.notify_one();
        }
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn prefetch(shared: Arc<Shared>, voice: orange_program::presenter::Voice) {
    loop {
        let (index, text) = {
            let mut s = shared.state.lock().expect("programme");
            loop {
                if s.quit {
                    return;
                }
                if let Some(index) = [s.index, s.next()]
                    .into_iter()
                    .flatten()
                    .find(|i| !s.cache.contains_key(i))
                {
                    break (index, s.items[index].text.clone());
                }
                s = shared.changed.wait(s).expect("programme");
            }
        };
        let cancelled = || {
            let s = shared.state.lock().expect("programme");
            s.quit || !s.wants(index)
        };
        let prepared = match orange_voice::programme_pcm_with(&text, &voice, &cancelled) {
            Ok(Some(data)) if !data.is_empty() => Prepared::Audio(data),
            Ok(None) => continue,
            Ok(Some(_)) => Prepared::Failed("合成音频为空".into()),
            Err(e) => Prepared::Failed(e.to_string()),
        };
        let mut s = shared.state.lock().expect("programme");
        if !s.quit && s.wants(index) {
            s.cache.insert(index, prepared);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sheet() -> Rundown {
        Rundown {
            items: ["第一段", "第二段"]
                .map(|t| Segment {
                    title: t.into(),
                    text: t.into(),
                    kind: Kind::Narration,
                })
                .into(),
            looping: true,
            ..Default::default()
        }
    }
    #[test]
    fn loop_skips_the_opening_and_manual_overrides_respect_policy() {
        let mut run = Run::new("欢迎", &sheet());
        run.advance();
        run.position = 321;
        run.set_override(Some(1));
        run.set_override(None);
        assert_eq!((run.index, run.position), (Some(1), 321));
        run.after = AfterInsert::Next;
        run.set_override(Some(1));
        assert_eq!((run.index, run.position), (Some(2), 0));
        run.set_override(Some(1));
        assert_eq!(run.index, Some(2));
        run.advance();
        assert_eq!((run.index, run.cycle), (Some(1), 2));
    }
}
