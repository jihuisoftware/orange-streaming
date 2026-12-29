//! The programme lane owns its PCM cursor independently of the on-demand dialogue lane.
#[cfg(target_os = "macos")]
use crate::apple_speech as orange_voice;
use crate::{encode::RATE, monitor};
use orange_program::rundown::{AfterInsert, Kind, Rundown, Segment};
use orange_program::team::programme::{Operation, Progress, State};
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
    report: fn(Value),
    timing: Option<crate::live_voice::Timing>,
    items: Vec<Segment>,
    looping: bool,
    repeat_from: usize,
    after: AfterInsert,
    index: Option<usize>,
    position: usize,
    // The desk must see one committed (sample, cursor) pair even while
    // the encoder is working on a later frame. The current clock still
    // timestamps commands, segment transitions and the start of a visit.
    cursor_clock: u64,
    clock: u64,
    epoch: u64,
    revision: u64,
    cycle: u64,
    armed: bool,
    awaiting_segment: bool,
    paused: bool,
    // A block already submitted to the encoders can still advance the
    // cursor. Do not advertise a stable paused position before its receipt.
    in_flight: bool,
    human: bool,
    // At most one additional clip, prepared while the operator has the floor.
    return_index: Option<usize>,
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
                gestures: sheet.opening_gestures.clone(),
                title: "房间开场词".into(),
                text: opening.into(),
                kind: Kind::Opening,
            });
        }
        let repeat_from = items.len();
        items.extend_from_slice(&sheet.items);
        let index = (!items.is_empty()).then_some(0);
        Self {
            report: monitor::report,
            timing: None,
            items,
            looping: sheet.looping,
            repeat_from,
            after: sheet.after_insert,
            index,
            position: 0,
            cursor_clock: 0,
            clock: 0,
            epoch: 0,
            revision: 0,
            cycle: 1,
            armed: false,
            awaiting_segment: false,
            paused: false,
            in_flight: false,
            human: false,
            return_index: None,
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
        self.index == Some(i) || self.next() == Some(i) || self.return_index == Some(i)
    }
    fn reserve_return(&mut self, target: Option<usize>) {
        self.return_index = target;
        let keep = [self.index, self.next(), target];
        self.cache.retain(|i, _| keep.contains(&Some(*i)));
    }
    fn return_plan(&self) -> Option<Value> {
        if !self.human || self.awaiting_segment {
            return None;
        }
        let state = match self.return_index {
            None => "idle",
            Some(i) => match self.cache.get(&i) {
                Some(Prepared::Audio(_)) => "ready",
                Some(Prepared::Failed(_)) => "failed",
                None => "preparing",
            },
        };
        Some(json!({"version":1,"index":self.return_index,"state":state}))
    }
    fn seek(&mut self, index: Option<usize>) {
        self.timing = None;
        self.index = index;
        self.position = 0;
        self.cursor_clock = self.clock;
        self.in_flight = false;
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
    fn status(&self) -> State {
        if self.human {
            return State::Human;
        }
        let Some(i) = self.index else {
            return if self.awaiting_segment {
                State::AwaitingSegment
            } else {
                State::Completed
            };
        };
        if matches!(self.cache.get(&i), Some(Prepared::Failed(_))) {
            return State::Failed;
        }
        if self.paused {
            return if self.in_flight {
                State::Pausing
            } else {
                State::Paused
            };
        }
        if self.hold {
            return State::Held;
        }
        if self.override_active.is_some() {
            return State::Interrupted;
        }
        if !self.armed {
            return State::WaitingOutput;
        }
        if self.cache.contains_key(&i) {
            State::Playing
        } else {
            State::Preparing
        }
    }
    fn progress(&self) -> Progress {
        Progress {
            state: self.status(),
            revision: self.revision,
            cycle: self.cycle,
            count: self.items.len(),
            index: self.index,
            position_ms: self.position as u64 * 1000 / RATE as u64,
            total_ms: self.index.and_then(|i| match self.cache.get(&i)? {
                Prepared::Audio(p) => Some(p.len() as u64 * 1000 / RATE as u64),
                _ => None,
            }),
            looping: self.looping,
            inserting: self.override_active.is_some(),
        }
    }
    fn team_apply(&mut self, expected: u64, op: Operation) -> Result<(), &'static str> {
        if self.revision != expected || !self.progress().allows(op) {
            return Err("stale or unavailable programme control");
        }
        match op {
            Operation::Pause => self.apply(Control::Pause)?,
            Operation::Resume => self.apply(Control::Resume)?,
            Operation::Skip => self.apply(Control::Skip)?,
            Operation::PlayFrom { index } => {
                // Seek and unpause under the same lock. An outstanding encode
                // for the previous segment cannot move this new cursor.
                self.apply(Control::Jump { index })?;
                self.awaiting_segment = false;
                self.apply(Control::Resume)?;
            }
        }
        Ok(())
    }
    fn note(&self, kind: &str) {
        (self.report)(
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
pub struct Block<const N: usize> {
    sample_48k: u64,
    pub gesture_frame: Option<crate::gestures::ScriptFrame>,
    timing: crate::live_voice::Timing,
    pub caption: Option<crate::captions::Cue>,
    pub pcm: [i16; N],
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
        await_segment: bool,
    ) -> Option<Self> {
        if !sheet.scripted(opening) {
            return None;
        }
        let mut run = Run::new(opening, sheet);
        if await_segment {
            // No cursor means neither prefetch nor a temporary insertion
            // can start the old script on a replacement worker.
            run.index = None;
            run.awaiting_segment = true;
        }
        let shared = Arc::new(Shared {
            state: Mutex::new(run),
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
    pub fn handoff(&self, human: bool) {
        let mut s = self.shared.state.lock().expect("programme");
        s.human = human;
        s.reserve_return(None);
        s.override_active = None;
        s.mouth = 0.;
        s.revision += 1;
    }
    /// Called with the handoff gate closed. Synthesis is performed only by
    /// the existing prefetch thread, never on the audio or command thread.
    pub fn script_return(
        &self,
        expected: u64,
        index: usize,
        play: bool,
    ) -> Result<(), &'static str> {
        let mut s = self.shared.state.lock().expect("programme");
        if !s.human
            || s.quit
            || s.awaiting_segment
            || s.revision != expected
            || index >= s.items.len()
        {
            return Err("programme changed");
        }
        if play {
            if s.return_index != Some(index)
                || !matches!(s.cache.get(&index), Some(Prepared::Audio(_)))
            {
                return Err("programme segment not ready");
            }
            s.return_index = None;
            s.seek(Some(index));
            s.paused = false;
            s.hold = false;
            s.override_active = None;
            s.human = false;
            s.note("return_selected");
        } else {
            s.reserve_return(Some(index));
            if matches!(s.cache.get(&index), Some(Prepared::Failed(_))) {
                s.cache.remove(&index);
            }
            s.revision += 1;
        }
        self.shared.changed.notify_one();
        Ok(())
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
        if s.awaiting_segment || s.revision != expected {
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
    pub fn progress(&self) -> Progress {
        self.shared.state.lock().expect("programme").progress()
    }
    pub fn team_command(&self, expected: u64, operation: Operation) -> bool {
        let mut s = self.shared.state.lock().expect("programme");
        if s.quit || s.team_apply(expected, operation).is_err() {
            return false;
        }
        self.shared.changed.notify_one();
        true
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
            "cursor_samples":s.position,"sample_48k":s.cursor_clock,"position_ms":s.position as u64*1000/RATE as u64,"total_ms":total,"error":error,
            "handback":s.return_plan(),
            "segments":s.items.iter().map(|i|json!({"title":i.title,"kind":i.kind,"gestures":i.gestures})).collect::<Vec<_>>()})
    }
    pub fn block<const N: usize>(
        &self,
        manual: Option<u64>,
        can_send: bool,
        sample: u64,
        captions: bool,
        delay_ms: u16,
    ) -> Option<Block<N>> {
        let mut s = self.shared.state.lock().expect("programme");
        // Pauses and insertions have no script PCM awaiting an encoder.
        // Their clock advances immediately, while the script stays put.
        // A later tick also retires any frame the renderer never submitted.
        let previous_clock = s.cursor_clock;
        s.clock = sample;
        s.cursor_clock = sample;
        s.in_flight = false;
        if s.human {
            return None;
        }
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
        let mut timing = s
            .timing
            .unwrap_or_else(|| crate::live_voice::Timing::new(delay_ms));
        let (ahead, silence) = timing.next::<N>();
        let count = (samples.len() - s.position).min(N - silence);
        let start = (s.position + ahead).min(samples.len());
        let visual = &samples[start..(start + N).min(samples.len())];
        // Use the same visual position as lip sync and captions. Audio
        // delay can leave the PCM cursor at zero over several blocks.
        let marks = &s.items[i].gestures;
        let gesture_frame =
            (!marks.is_empty() && !visual.is_empty()).then(|| crate::gestures::ScriptFrame {
                segment: (i >= s.repeat_from).then(|| (i + 1 - s.repeat_from) as u8),
                cycle: s.cycle,
                visit: s.epoch + 1,
                mark: orange_program::gesture::script::due(marks, start, N, samples.len()),
            });
        let caption = (captions && !visual.is_empty()).then(|| {
            let segment = &s.items[i];
            let title = if segment.kind == Kind::Product {
                segment.title.as_str()
            } else {
                ""
            };
            crate::captions::Cue::new(
                &segment.text,
                title,
                start + visual.len() / 2,
                samples.len(),
            )
        });
        let mut pcm = [0; N];
        pcm[silence..silence + count].copy_from_slice(&samples[s.position..s.position + count]);
        let rms = (visual
            .iter()
            .map(|&v| (f32::from(v) / 32768.).powi(2))
            .sum::<f32>()
            / N as f32)
            .sqrt();
        s.mouth = s.mouth * 0.25 + 0.75 * ((rms - 0.006) * 650.).clamp(0., 100.);
        // Keep the last coherent pair visible until encoded() commits
        // this block's clock and the new PCM position together.
        s.cursor_clock = previous_clock;
        s.in_flight = true;
        Some(Block {
            sample_48k: sample,
            gesture_frame,
            timing,
            caption,
            pcm,
            mouth: s.mouth.round() as u8,
            epoch: s.epoch,
            offset: s.position,
            count,
        })
    }
    pub fn encoded<const N: usize>(&self, b: &Block<N>) {
        let mut s = self.shared.state.lock().expect("programme");
        if !s.in_flight || b.epoch != s.epoch || b.offset != s.position || b.sample_48k != s.clock {
            return;
        }
        s.in_flight = false;
        let Some(i) = s.index else {
            return;
        };
        let Some(Prepared::Audio(samples)) = s.cache.get(&i) else {
            return;
        };
        let len = samples.len();
        s.timing = Some(b.timing);
        if s.position == 0 && b.count > 0 {
            s.note("segment_started");
        }
        s.cursor_clock = b.sample_48k;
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
                if let Some(index) = [s.return_index, s.index, s.next()]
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
    use crate::encode::FRAME_SAMPLES;
    fn sheet() -> Rundown {
        Rundown {
            items: ["第一段", "第二段"]
                .map(|t| Segment {
                    gestures: Vec::new(),
                    title: t.into(),
                    text: t.into(),
                    kind: Kind::Narration,
                })
                .into(),
            looping: true,
            ..Default::default()
        }
    }
    // Drive encoded blocks without sharing the process-wide session monitor.
    fn isolated(mut run: Run) -> Player {
        run.report = |_| {};
        Player {
            shared: Arc::new(Shared {
                state: Mutex::new(run),
                changed: Condvar::new(),
            }),
        }
    }
    #[test]
    fn script_gestures_follow_visual_lookahead_with_a_fractional_audio_delay() {
        use orange_program::gesture::{Action, script::Mark};
        let mut sheet = sheet();
        sheet.items[0].gestures = [0, 40, 80, 120, 160, 200]
            .map(|at_ms| Mark {
                at_ms,
                action: Action::Greet,
            })
            .to_vec();
        let mut run = Run::new("", &sheet);
        run.armed = true;
        run.cache.insert(0, Prepared::Audio(vec![4000; 9600]));
        let p = isolated(run);
        let mut seen = vec![];
        for i in 0..8 {
            let b = p
                .block::<FRAME_SAMPLES>(None, true, i * 1920, false, 113)
                .unwrap();
            if let Some(f) = b.gesture_frame {
                assert_eq!((f.segment, f.visit, f.cycle), (Some(1), 1, 1));
                if let Some(m) = f.mark {
                    seen.push((i, m.at_ms));
                }
            }
            p.encoded(&b);
        }
        assert_eq!(seen, [(0, 0), (1, 40), (2, 80), (3, 120), (4, 160)]);
    }
    #[test]
    fn script_gestures_repeat_the_item_but_never_the_opening() {
        use orange_program::gesture::{Action, script::Mark};
        let mut sheet = sheet();
        sheet.items.truncate(1);
        sheet.opening_gestures = vec![Mark {
            at_ms: 0,
            action: Action::Greet,
        }];
        sheet.items[0].gestures = vec![Mark {
            at_ms: 0,
            action: Action::Blink,
        }];
        let mut run = Run::new("One", &sheet);
        run.armed = true;
        for index in 0..2 {
            run.cache.insert(index, Prepared::Audio(vec![5000; 1920]));
        }
        let p = isolated(run);
        for i in 0..4 {
            let b = p
                .block::<FRAME_SAMPLES>(None, true, i * 1920, false, 0)
                .unwrap();
            let f = b.gesture_frame.unwrap();
            assert_eq!(f.visit, i + 1);
            assert_eq!(f.segment, (i > 0).then_some(1));
            assert_eq!(f.cycle, i.max(1));
            assert_eq!(
                f.mark.unwrap().action,
                if i == 0 { Action::Greet } else { Action::Blink }
            );
            p.encoded(&b);
        }
    }
    #[test]
    fn non_aligned_voice_offset_preserves_every_sample_and_can_be_cancelled_before_onset() {
        let mut run = Run::new("", &sheet());
        run.armed = true;
        run.cache.insert(0, Prepared::Audio(vec![8000; 10000]));
        let player = Player {
            shared: Arc::new(Shared {
                state: Mutex::new(run),
                changed: Condvar::new(),
            }),
        };
        let first = player
            .block::<FRAME_SAMPLES>(None, true, 0, true, 57)
            .unwrap();
        assert!(first.pcm.iter().all(|&s| s == 0));
        assert!(first.caption.is_some() && first.mouth > 0);
        player.encoded(&first);
        assert_eq!(player.snapshot()["cursor_samples"], 0);
        player.handoff(true);
        assert!(
            player
                .block::<FRAME_SAMPLES>(None, true, 1920, true, 0)
                .is_none()
        );
        player.handoff(false);
        let start = player
            .block::<FRAME_SAMPLES>(None, true, 3840, true, 0)
            .unwrap();
        assert!(start.pcm[..816].iter().all(|&s| s == 0));
        assert!(start.pcm[816..].iter().all(|&s| s == 8000));
        assert_eq!(start.count, 1104);
    }

    #[test]
    fn pause_waits_for_the_outstanding_encoded_block_before_reporting_a_stable_cursor() {
        let mut run = Run::new("", &sheet());
        run.armed = true;
        run.position = 400;
        run.cache.insert(0, Prepared::Audio(vec![500; 10000]));
        let player = Player {
            shared: Arc::new(Shared {
                state: Mutex::new(run),
                changed: Condvar::new(),
            }),
        };
        let in_flight = player.block::<1920>(None, true, 4800, false, 0).unwrap();
        player
            .shared
            .state
            .lock()
            .unwrap()
            .apply(Control::Pause)
            .unwrap();
        assert_eq!(player.snapshot()["state"], "pausing");
        player.encoded(&in_flight);
        let paused = player.snapshot();
        assert_eq!(paused["state"], "paused");
        assert_eq!(paused["cursor_samples"], 2320);
        player.encoded(&in_flight);
        assert!(player.block::<1920>(None, true, 6720, false, 0).is_none());
        assert_eq!(
            player.snapshot()["cursor_samples"],
            paused["cursor_samples"]
        );
    }
    #[test]
    fn paused_and_manual_blocks_advance_the_clock_without_moving_the_script() {
        let mut state = Run::new("", &sheet());
        state.armed = true;
        state.cache.insert(0, Prepared::Audio(vec![300; 19200]));
        let player = isolated(state);
        let first = player.block::<1920>(None, true, 1920, false, 0).unwrap();
        player.encoded(&first);
        let rev = player.command("pause".into(), 0, Control::Pause).unwrap();
        for sample in [3840, 5760] {
            assert!(player.block::<1920>(None, true, sample, false, 0).is_none());
            assert_eq!(player.snapshot()["sample_48k"], sample);
            assert_eq!(player.snapshot()["cursor_samples"], 1920);
        }
        assert!(
            player
                .block::<1920>(Some(7), true, 7680, false, 0)
                .is_none()
        );
        assert_eq!(player.snapshot()["sample_48k"], 7680);
        assert_eq!(player.snapshot()["cursor_samples"], 1920);
        assert!(player.block::<1920>(None, true, 9600, false, 0).is_none());
        assert_eq!(player.snapshot()["sample_48k"], 9600);
        assert!(player.progress().revision > rev);
        player
            .command("resume".into(), player.progress().revision, Control::Resume)
            .unwrap();
        let resumed = player.block::<1920>(None, true, 11520, false, 0).unwrap();
        assert_eq!(player.snapshot()["sample_48k"], 9600);
        player.encoded(&resumed);
        assert_eq!(player.snapshot()["sample_48k"], 11520);
        assert_eq!(player.snapshot()["cursor_samples"], 3840);
    }

    #[test]
    fn a_late_receipt_cannot_consume_another_delayed_block_at_the_same_offset() {
        let mut state = Run::new("", &sheet());
        state.armed = true;
        state.cache.insert(0, Prepared::Audio(vec![300; 9600]));
        let player = isolated(state);
        let first = player.block::<1600>(None, true, 3200, false, 100).unwrap();
        assert_eq!(first.count, 0);
        player.encoded(&first);
        let second = player.block::<1600>(None, true, 4800, false, 100).unwrap();
        assert_eq!(first.offset, second.offset);
        player.encoded(&first);
        assert_eq!(player.snapshot()["sample_48k"], 3200);
        player.encoded(&second);
        assert_eq!(player.snapshot()["sample_48k"], 4800);
    }
    #[test]
    fn resumed_cursor_uses_the_clock_of_its_encoded_block() {
        fn run<const N: usize>() {
            let mut state = Run::new("", &sheet());
            state.armed = true;
            state.cache.insert(0, Prepared::Audio(vec![300; N * 8]));
            let player = isolated(state);
            let step = N as u64;
            let first = player.block::<N>(None, true, step, false, 0).unwrap();
            player.encoded(&first);
            let paused = player.command("pause".into(), 0, Control::Pause).unwrap();
            assert!(player.block::<N>(None, true, step * 2, false, 0).is_none());
            player
                .command("resume".into(), paused, Control::Resume)
                .unwrap();
            let resumed = player.block::<N>(None, true, step * 6, false, 0).unwrap();
            player.encoded(&resumed);
            let cursor = || {
                let snap = player.snapshot();
                (
                    snap["sample_48k"].as_u64().unwrap(),
                    snap["cursor_samples"].as_u64().unwrap(),
                )
            };
            assert_eq!(cursor(), (step * 6, step * 2));
            // Deliberately observe between fetching the next PCM and the
            // encoder receipt. This is the timing of a concurrent desk poll.
            let next = player.block::<N>(None, true, step * 7, false, 0).unwrap();
            assert_eq!(cursor(), (step * 6, step * 2));
            player.encoded(&next);
            assert_eq!(cursor(), (step * 7, step * 3));
        }
        run::<1600>();
        run::<1920>();
    }

    #[test]
    fn team_choice_invalidates_a_late_block_without_consuming_the_new_segment() {
        let mut run = Run::new("", &sheet());
        run.armed = true;
        run.cache.insert(0, Prepared::Audio(vec![200; 10000]));
        run.cache.insert(1, Prepared::Audio(vec![700; 10000]));
        let player = Player {
            shared: Arc::new(Shared {
                state: Mutex::new(run),
                changed: Condvar::new(),
            }),
        };
        let old = player.block::<1920>(None, true, 0, false, 0).unwrap();
        assert!(player.team_command(0, Operation::PlayFrom { index: 1 }));
        assert!(!player.team_command(0, Operation::Pause));
        let next = player.block::<1920>(None, true, 1920, false, 0).unwrap();
        assert_eq!(next.pcm[0], 700);
        player.encoded(&old);
        assert_eq!(player.progress().position_ms, 0);
        assert_eq!(player.progress().index, Some(1));
        // The acknowledgement for the old epoch must leave the new block
        // in flight, even though both have offset zero.
        assert!(player.team_command(player.progress().revision, Operation::Pause));
        assert_eq!(player.progress().state, State::Pausing);
    }

    #[test]
    fn an_insert_during_recovery_cannot_arm_the_rundown() {
        let mut run = Run::new("", &sheet());
        run.index = None;
        run.awaiting_segment = true;
        assert!(run.set_override(Some(10)));
        assert!(
            run.team_apply(run.revision, Operation::PlayFrom { index: 0 })
                .is_err()
        );
        assert!(run.set_override(None));
        assert_eq!(run.status(), State::AwaitingSegment);
        assert!(run.team_apply(run.revision, Operation::Resume).is_err());
        assert!(run.next().is_none());
        run.team_apply(run.revision, Operation::PlayFrom { index: 1 })
            .unwrap();
        assert_eq!(run.index, Some(1));
        assert!(!run.awaiting_segment);
    }
    #[test]
    fn prepared_return_is_silent_until_confirmed_and_starts_at_the_chosen_first_sample() {
        for n in [1600, 1920] {
            let mut run = Run::new("Opening", &sheet());
            run.armed = true;
            run.cache.insert(0, Prepared::Audio(vec![100; 12000]));
            run.cache.insert(1, Prepared::Audio(vec![200; 12000]));
            let p = isolated(run);
            let first = p.block::<1600>(None, true, 0, false, 0).unwrap();
            p.encoded(&first);
            let late = p.block::<1600>(None, true, 1600, false, 0).unwrap();
            p.handoff(true);
            let revision = p.snapshot()["revision"].as_u64().unwrap();
            assert!(p.script_return(revision, 3, false).is_err());
            assert!(p.script_return(revision, 1, true).is_err());
            p.script_return(revision, 2, false).unwrap();
            let next = revision + 1;
            assert_eq!(p.snapshot()["handback"]["state"], "preparing");
            assert!(p.script_return(next, 2, true).is_err());
            assert!(p.block::<1600>(None, true, 3200, true, 0).is_none());
            assert_eq!(p.snapshot()["cursor_samples"], 1600);
            {
                let mut state = p.shared.state.lock().unwrap();
                assert!(state.wants(2));
                state
                    .cache
                    .insert(2, Prepared::Failed("unavailable".into()));
            }
            assert_eq!(p.snapshot()["handback"]["state"], "failed");
            assert!(p.script_return(next, 2, true).is_err());
            p.script_return(next, 2, false).unwrap();
            {
                let mut state = p.shared.state.lock().unwrap();
                assert!(!state.cache.contains_key(&2));
                state
                    .cache
                    .insert(2, Prepared::Audio((1..=12000).collect()));
                state.paused = true;
                state.hold = true;
            }
            assert_eq!(p.snapshot()["handback"]["state"], "ready");
            assert!(p.script_return(next, 2, true).is_err());
            assert!(p.script_return(next + 1, 1, true).is_err());
            assert_eq!(p.snapshot()["state"], "human");
            p.script_return(next + 1, 2, true).unwrap();
            assert!(p.script_return(next + 1, 2, true).is_err());
            p.encoded(&late);
            let ready = p.snapshot();
            assert!(ready["handback"].is_null());
            assert_eq!(ready["index"], 2);
            assert_eq!(ready["cursor_samples"], 0);
            assert_eq!(ready["state"], "playing");
            let start = |pcm: &[i16]| assert_eq!((pcm[0], pcm[1], pcm[n - 1]), (1, 2, n as i16));
            if n == 1600 {
                let b = p.block::<1600>(None, true, 4800, true, 0).unwrap();
                start(&b.pcm);
                p.encoded(&b);
            } else {
                let b = p.block::<1920>(None, true, 4800, true, 0).unwrap();
                start(&b.pcm);
                p.encoded(&b);
            }
            assert_eq!(p.snapshot()["cursor_samples"], n);
        }
    }

    #[test]
    fn changing_the_return_target_releases_unused_audio_and_ordinary_return_keeps_pause() {
        let mut sheet = sheet();
        sheet.items.extend_from_within(..);
        let mut run = Run::new("", &sheet);
        run.cache.insert(0, Prepared::Audio(vec![1; 8000]));
        run.cache.insert(1, Prepared::Audio(vec![2; 8000]));
        run.paused = true;
        run.position = 720;
        let p = isolated(run);
        p.handoff(true);
        let revision = p.snapshot()["revision"].as_u64().unwrap();
        p.script_return(revision, 2, false).unwrap();
        p.shared
            .state
            .lock()
            .unwrap()
            .cache
            .insert(2, Prepared::Audio(vec![3; 8000]));
        p.script_return(revision + 1, 3, false).unwrap();
        {
            let state = p.shared.state.lock().unwrap();
            assert!(!state.wants(2) && state.wants(3));
            assert_eq!(state.cache.len(), 2);
        }
        p.handoff(false);
        assert!(p.script_return(revision + 2, 3, true).is_err());
        assert_eq!(p.snapshot()["state"], "paused");
        assert_eq!(p.snapshot()["cursor_samples"], 720);
        assert!(!p.shared.state.lock().unwrap().wants(3));
    }

    #[test]
    fn human_handoff_preserves_pause_hold_and_last_submitted_pcm() {
        for (paused, held) in [(false, false), (true, false), (false, true)] {
            let mut run = Run::new("", &sheet());
            run.paused = paused;
            run.hold = held;
            run.armed = true;
            run.position = 700;
            run.override_active = Some(7);
            run.cache
                .insert(0, Prepared::Audio((0..9000).map(|n| n as i16).collect()));
            let player = Player {
                shared: Arc::new(Shared {
                    state: Mutex::new(run),
                    changed: Condvar::new(),
                }),
            };
            player.handoff(true);
            assert_eq!(player.snapshot()["state"], "human");
            assert!(
                player
                    .block::<FRAME_SAMPLES>(None, true, 1920, true, 0)
                    .is_none()
            );
            assert_eq!(player.snapshot()["cursor_samples"], 700);
            player.handoff(false);
            let block = player.block::<FRAME_SAMPLES>(None, true, 3840, true, 0);
            if paused || held {
                assert!(block.is_none());
                assert_eq!(
                    player.snapshot()["state"],
                    if paused { "paused" } else { "held" }
                );
            } else {
                let block = block.unwrap();
                assert_eq!(block.pcm[0], 700);
                player.encoded(&block);
                assert_eq!(player.snapshot()["cursor_samples"], 700 + FRAME_SAMPLES);
            }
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
