#[cfg(target_os = "macos")]
use crate::apple_speech as orange_voice;
use crate::monitor;
use orange_dialogue::{Dialogue, Exchange, Reply};
use serde_json::json;
use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::watch;

/// Local sequence only. Never send a provider message ID or nickname to
/// the media worker, the diagnostics journal or the model.
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub number: u64,
    pub target: u8,
    pub connection: i64,
}
#[derive(Clone, PartialEq, Eq)]
pub enum Prompt {
    Say(String),
    Ask {
        model: String,
        question: String,
        comment: Option<Selection>,
    },
}
impl Prompt {
    fn valid(&self) -> bool {
        match self {
            Self::Say(text) => !text.trim().is_empty() && text.chars().count() <= 2000,
            Self::Ask {
                model, question, ..
            } => {
                !model.trim().is_empty()
                    && model.len() <= 256
                    && !question.trim().is_empty()
                    && question.chars().count() <= 800
            }
        }
    }
}
struct Clip {
    text: String,
    pcm: Vec<i16>,
}
struct Turn {
    comment: Option<Selection>,
    review_required: bool,
    draft_ready: bool,
    approved: Option<String>,
    deadline: std::time::Instant,
    clauses: usize,
    id: u64,
    question: Option<String>,
    ready: VecDeque<Clip>,
    complete_text: Option<String>,
    spoken: String,
    first_sample: Option<u64>,
    first_audible: Option<u64>,
    end_sample: u64,
}
#[derive(Default)]
struct State {
    last_selection: u64,
    turn: Option<Turn>,
    pending_stop: Option<u64>,
    history: Vec<Exchange>,
    accepted: VecDeque<(String, u64, Prompt)>,
}
impl State {
    fn remember(&mut self, question: String, answer: String) {
        if self.history.len() >= 6 {
            self.history.remove(0);
        }
        self.history.push(Exchange { question, answer });
    }
    fn abandon(&mut self) {
        if let Some(turn) = self.turn.take()
            && !turn.spoken.trim().is_empty()
            && let Some(question) = turn.question
        {
            self.remember(question, format!("{}（播报被打断）", turn.spoken));
        }
    }
}

pub struct Voice {
    review_answers: bool,
    wait_limit: Duration,
    generation: Arc<AtomicU64>,
    jobs: watch::Sender<Option<(u64, Prompt)>>,
    state: Arc<Mutex<State>>,
}
struct Host {
    profile: orange_program::presenter::Presenter,
    character: String,
    materials: orange_program::materials::Catalog,
    review: bool,
}
impl Voice {
    pub fn start(
        character: String,
        wait_limit: Duration,
        materials: orange_program::materials::Catalog,
        review_answers: bool,
        profile: orange_program::presenter::Presenter,
    ) -> io::Result<Self> {
        let generation = Arc::new(AtomicU64::new(0));
        let active = Arc::clone(&generation);
        let state = Arc::new(Mutex::new(State::default()));
        let pipeline = Arc::clone(&state);
        let (jobs, mut changes) = watch::channel::<Option<(u64, Prompt)>>(None);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let mut dialogue = Dialogue::with_dispatch_observer(crate::meter::model_dispatch)?;
        let host = Host {
            profile,
            character,
            materials,
            review: review_answers,
        };
        std::thread::spawn(move || {
            while rt.block_on(changes.changed()).is_ok() {
                let Some((id, prompt)) = changes.borrow_and_update().clone() else {
                    continue;
                };
                let cancelled = || active.load(Ordering::Acquire) != id;
                let result = prepare(id, prompt, &host, &pipeline, &mut dialogue, &cancelled);
                if let Err(error) = result {
                    let mut state = pipeline.lock().expect("live voice");
                    if state.turn.as_ref().is_some_and(|turn| turn.id == id) {
                        state.abandon();
                        monitor::report(
                            json!({"cue":{"generation":id,"state":"failed","error":error}}),
                        );
                    }
                }
            }
        });
        Ok(Self {
            review_answers,
            wait_limit,
            generation,
            jobs,
            state,
        })
    }
    pub fn submit(&self, key: String, prompt: Prompt, opening: bool) -> Result<u64, &'static str> {
        if key.is_empty() || key.len() > 96 || !prompt.valid() {
            return Err("invalid cue");
        }
        let mut s = self.state.lock().expect("live voice");
        if let Some((_, id, previous)) = s.accepted.iter().find(|(k, _, _)| k == &key) {
            return if previous == &prompt {
                Ok(*id)
            } else {
                Err("cue ID reused with different content")
            };
        }
        if opening && self.generation.load(Ordering::Acquire) != 0 {
            return Ok(0);
        }
        let comment = match &prompt {
            Prompt::Ask { comment, .. } => *comment,
            _ => None,
        };
        if let Some(tag) = comment {
            if tag.number <= s.last_selection || s.turn.is_some() {
                return Err("selection is stale or voice busy");
            }
            s.last_selection = tag.number;
        }
        if let Some(old) = &s.turn
            && old.comment.is_some()
        {
            monitor::report(json!({"cue":{"generation":old.id,"state":"cancelled"}}));
        }
        s.abandon();
        s.pending_stop = None;
        let id = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        if s.accepted.len() >= 128 {
            s.accepted.pop_front();
        }
        s.accepted.push_back((key, id, prompt.clone()));
        let (question, status) = match &prompt {
            Prompt::Ask { question, .. } => (Some(question.clone()), "thinking"),
            Prompt::Say(_) => (None, "synthesizing"),
        };
        s.turn = Some(Turn {
            comment,
            review_required: comment.is_some() || (self.review_answers && question.is_some()),
            draft_ready: false,
            approved: None,
            deadline: std::time::Instant::now() + self.wait_limit,
            id,
            question,
            ready: VecDeque::new(),
            complete_text: None,
            spoken: String::new(),
            first_sample: None,
            first_audible: None,
            end_sample: 0,
            clauses: 0,
        });
        monitor::report(json!({"cue":{"generation":id,"state":status,"comment":comment}}));
        self.jobs.send_replace(Some((id, prompt)));
        Ok(id)
    }
    pub fn review(&self, id: u64, approved: Option<String>) -> Result<(), &'static str> {
        let mut s = self.state.lock().expect("live voice");
        let t = s
            .turn
            .as_mut()
            .filter(|t| t.id == id)
            .ok_or("stale answer")?;
        if !t.review_required
            || !t.draft_ready
            || t.first_sample.is_none() && std::time::Instant::now() >= t.deadline
        {
            return Err("answer not awaiting review");
        }
        if let Some(text) = approved {
            let text = text.trim();
            if text.is_empty() || text.chars().count() > 2000 {
                return Err("invalid reviewed text");
            }
            if let Some(previous) = &t.approved {
                return if previous == text {
                    Ok(())
                } else {
                    Err("review already committed")
                };
            }
            t.approved = Some(text.into());
            t.deadline = std::time::Instant::now() + self.wait_limit;
            monitor::report(json!({"cue":{"generation":id,"state":"approved","draft":null}}));
        } else {
            if t.approved.is_some() {
                return Err("review already committed");
            }
            self.generation.fetch_add(1, Ordering::AcqRel);
            s.abandon();
            self.jobs.send_replace(None);
            monitor::report(json!({"cue":{"generation":id,"state":"rejected","draft":null}}));
        }
        Ok(())
    }
    pub fn waiting_for_approval(&self, id: u64) -> bool {
        self.state
            .lock()
            .expect("live voice")
            .turn
            .as_ref()
            .is_some_and(|t| t.id == id && t.review_required && t.approved.is_none())
    }
    pub fn withdraw(&self, number: u64) {
        let mut s = self.state.lock().expect("live voice");
        if s.turn
            .as_ref()
            .and_then(|t| t.comment)
            .is_some_and(|c| c.number == number)
        {
            self.cancel_locked(&mut s);
        }
    }
    /// A delayed key press must never cancel a newer answer or discard
    /// an answer already waiting for editorial approval.
    pub fn interrupt_for_question(&self, expected: u64, hold: impl FnOnce()) -> Option<u64> {
        let mut s = self.state.lock().expect("live voice");
        if s.turn.as_ref().is_some_and(|t| {
            t.id != expected || (t.draft_ready && t.approved.is_none() && t.review_required)
        }) || monitor::cue_generation() != expected
        {
            return None;
        }
        hold();
        Some(self.cancel_locked(&mut s))
    }
    pub fn cancel(&self) -> u64 {
        self.cancel_locked(&mut self.state.lock().expect("live voice"))
    }
    fn cancel_locked(&self, s: &mut State) -> u64 {
        if let Some(old) = &s.turn
            && old.comment.is_some()
        {
            monitor::report(json!({"cue":{"generation":old.id,"state":"cancelled"}}));
        }
        let id = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        s.abandon();
        s.pending_stop = Some(id);
        self.jobs.send_replace(None);
        monitor::report(json!({"cue":{"generation":id,"state":"cancelled"}}));
        id
    }
}

fn prepare(
    id: u64,
    prompt: Prompt,
    host: &Host,
    state: &Mutex<State>,
    dialogue: &mut Dialogue,
    cancelled: &impl Fn() -> bool,
) -> Result<(), String> {
    if cancelled() {
        return Ok(());
    }
    let mut first = true;
    let mut synthesize = |text: String| -> Result<(), String> {
        if cancelled() {
            return Ok(());
        }
        if first {
            monitor::report(json!({"cue":{"generation":id,"state":"synthesizing"}}));
            first = false;
        }
        // Hold at most two prepared clauses ahead of the audio clock.
        loop {
            if cancelled() {
                return Ok(());
            }
            let room = state
                .lock()
                .expect("live voice")
                .turn
                .as_ref()
                .is_some_and(|t| t.id == id && t.ready.len() < 2);
            if room {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let Some(pcm) = orange_voice::programme_pcm_with(&text, &host.profile.voice, cancelled)
            .map_err(|e| e.to_string())?
        else {
            return Ok(());
        };
        if let Some(t) = state
            .lock()
            .expect("live voice")
            .turn
            .as_mut()
            .filter(|t| t.id == id)
        {
            t.ready.push_back(Clip { text, pcm });
        }
        Ok(())
    };
    let full = match prompt {
        Prompt::Say(text) => {
            synthesize(text.clone())?;
            text
        }
        Prompt::Ask {
            model,
            question,
            comment,
        } => {
            let review = comment.is_some() || host.review;
            let history = state.lock().expect("live voice").history.clone();
            let references = dialogue.ask_presenter(
                &model,
                orange_dialogue::Host {
                    name: &host.character,
                    profile: &host.profile,
                },
                &history,
                &question,
                &host.materials,
                !review,
            );
            monitor::report(json!({"cue":{"generation":id,"material_refs":references}}));
            loop {
                if cancelled() {
                    dialogue.cancel();
                    return Ok(());
                }
                match dialogue.poll() {
                    Some(Reply::Clause(text)) if !review => synthesize(text)?,
                    Some(Reply::Clause(_)) => return Err("unexpected unreviewed stream".into()),
                    Some(Reply::Answer(full)) if review => {
                        {
                            let mut s = state.lock().expect("live voice");
                            let Some(t) = s.turn.as_mut().filter(|t| t.id == id) else {
                                return Ok(());
                            };
                            t.draft_ready = true;
                            monitor::report(
                                json!({"cue":{"generation":id,"state":"awaiting_review","draft":full}}),
                            );
                        }
                        let reviewed = loop {
                            if cancelled() {
                                return Ok(());
                            }
                            let decision = state
                                .lock()
                                .expect("live voice")
                                .turn
                                .as_ref()
                                .filter(|t| t.id == id)
                                .and_then(|t| t.approved.clone());
                            if let Some(text) = decision {
                                break text;
                            }
                            std::thread::sleep(Duration::from_millis(20));
                        };
                        synthesize(reviewed.clone())?;
                        break reviewed;
                    }
                    Some(Reply::Answer(full)) => break full,
                    Some(Reply::Error(e)) => return Err(e),
                    Some(Reply::Models(_) | Reply::Warmed(_)) => {
                        return Err("unexpected model status".into());
                    }
                    None => std::thread::sleep(Duration::from_millis(10)),
                }
            }
        }
    };
    if let Some(t) = state
        .lock()
        .expect("live voice")
        .turn
        .as_mut()
        .filter(|t| t.id == id)
    {
        if first {
            return Err("没有可朗读的回答内容".into());
        }
        t.complete_text = Some(full);
    }
    Ok(())
}

/// Advance only the visual cursor during the initial sync interval.
/// Speech stays in its cancellable clip and is never copied to a second
/// playback queue. Only audio actually sent advances the spoken position.
#[derive(Clone, Copy)]
pub struct Timing {
    delay: usize,
    remaining: usize,
}
impl Timing {
    pub fn new(ms: u16) -> Self {
        let delay = usize::from(ms) * (crate::encode::RATE / 1000);
        Self {
            delay,
            remaining: delay,
        }
    }
    pub fn next<const N: usize>(&mut self) -> (usize, usize) {
        let advance = self.delay - self.remaining;
        let silence = self.remaining.min(N);
        self.remaining -= silence;
        (advance, silence)
    }
}

#[derive(Default)]
pub struct Track {
    timing: Option<Timing>,
    pub caption: Option<crate::captions::Cue>,
    silence_id: Option<u64>,
    onset: Option<u64>,
    id: u64,
    clip: Option<Clip>,
    cursor: usize,
    mouth: f32,
    completed: Vec<String>,
}
impl Track {
    pub fn block<const N: usize>(
        &mut self,
        voice: &Voice,
        sample: u64,
        captions: bool,
        delay_ms: u16,
    ) -> ([i16; N], u8, Option<u64>) {
        self.caption = None;
        let mut block = [0; N];
        let mut s = voice.state.lock().expect("live voice");
        if let Some(turn) = &s.turn
            && turn.first_sample.is_none()
            && std::time::Instant::now() >= turn.deadline
        {
            let id = turn.id;
            voice.generation.fetch_add(1, Ordering::AcqRel);
            s.abandon();
            voice.jobs.send_replace(None);
            monitor::report(json!({"cue":{"generation":id,"state":"expired"}}));
        }
        let Some(turn) = &mut s.turn else {
            *self = Self::default();
            self.silence_id = s.pending_stop;
            return (block, 0, None);
        };
        if turn.review_required && turn.approved.is_none() {
            *self = Self::default();
            return (block, 0, None);
        }
        if self.id != turn.id {
            *self = Self {
                id: turn.id,
                ..Default::default()
            };
        }
        if self.timing.is_none() && !turn.ready.is_empty() {
            self.timing = Some(Timing::new(delay_ms));
        }
        let (mut ahead, silence) = self.timing.as_mut().map_or((0, 0), Timing::next::<N>);
        let mut visual_count = 0;
        let mut power = 0.;
        for (clip, offset) in self
            .clip
            .iter()
            .map(|c| (c, self.cursor))
            .chain(turn.ready.iter().map(|c| (c, 0)))
        {
            let available = clip.pcm.len() - offset;
            if ahead >= available {
                ahead -= available;
                continue;
            }
            let start = offset + ahead;
            ahead = 0;
            let n = (N - visual_count).min(clip.pcm.len() - start);
            if captions && (visual_count == 0 || n >= N / 2) {
                self.caption = Some(crate::captions::Cue::new(
                    &clip.text,
                    "",
                    start + n / 2,
                    clip.pcm.len(),
                ));
            }
            power += clip.pcm[start..start + n]
                .iter()
                .map(|&v| (f32::from(v) / 32768.).powi(2))
                .sum::<f32>();
            visual_count += n;
            if visual_count == N {
                break;
            }
        }
        let rms = (power / N as f32).sqrt();
        self.mouth = if visual_count == 0 {
            0.
        } else {
            self.mouth * 0.25 + 0.75 * ((rms - 0.006) * 650.).clamp(0., 100.)
        };
        let mut pos = silence;
        while pos < N {
            if self.clip.is_none() {
                let Some(clip) = turn.ready.pop_front() else {
                    break;
                };
                let start = *turn.first_sample.get_or_insert(sample + pos as u64);
                turn.clauses += 1;
                monitor::report(
                    json!({"cue":{"generation":self.id,"state":"speaking","clauses":turn.clauses,"start_sample_48k":start,"utterance":clip.text}}),
                );
                self.clip = Some(clip);
                self.cursor = 0;
            }
            let clip = self.clip.as_ref().unwrap();
            let n = (clip.pcm.len() - self.cursor).min(N - pos);
            block[pos..pos + n].copy_from_slice(&clip.pcm[self.cursor..self.cursor + n]);
            self.cursor += n;
            pos += n;
            if self.cursor == clip.pcm.len() {
                self.completed.push(self.clip.take().unwrap().text);
            }
        }
        if pos == silence {
            return (block, self.mouth.round() as u8, Some(self.id));
        }
        turn.end_sample = sample + pos as u64;
        if turn.first_audible.is_none() {
            const WINDOW: usize = 960;
            let voiced = block.chunks(WINDOW).position(|w| {
                let power: i64 = w.iter().map(|&v| i64::from(v) * i64::from(v)).sum();
                power > 650 * 650 * w.len() as i64
            });
            self.onset = voiced.map(|i| sample + (i * WINDOW) as u64);
        }
        (block, self.mouth.round() as u8, Some(self.id))
    }
    pub fn encoded(&mut self, voice: &Voice, audible: bool, silent: bool) {
        let mut s = voice.state.lock().expect("live voice");
        if let Some(id) = self.silence_id.take()
            && s.pending_stop == Some(id)
            && silent
        {
            s.pending_stop = None;
            monitor::report(json!({"programme_silence":{"generation":id}}));
        }
        let Some(turn) = s.turn.as_mut().filter(|t| t.id == self.id) else {
            self.completed.clear();
            return;
        };
        if let Some(sample) = self.onset.take()
            && audible
        {
            turn.first_audible = Some(sample);
            monitor::report(json!({"programme_onset":{"generation":self.id,"sample_48k":sample}}));
        }
        // Only complete clauses submitted to the encoder enter interruption history.
        if audible {
            for text in self.completed.drain(..) {
                turn.spoken.push_str(&text);
            }
        } else {
            self.completed.clear();
            turn.question = None;
        }
        if self.clip.is_some() || !turn.ready.is_empty() || turn.complete_text.is_none() {
            return;
        }
        let turn = s.turn.take().unwrap();
        let text = turn.complete_text.unwrap();
        let start = turn.first_sample.unwrap_or(turn.end_sample);
        if let Some(question) = turn.question {
            s.remember(question, text.clone());
        }
        monitor::report(
            json!({"cue":{"generation":self.id,"state":"finished","utterance":text,"clauses":turn.clauses,"start_sample_48k":start,"samples":turn.end_sample-start}}),
        );
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interrupted_history_only_contains_clauses_that_reached_the_encoder() {
        let mut state = State {
            turn: Some(Turn {
                comment: None,
                review_required: false,
                draft_ready: false,
                approved: None,
                deadline: std::time::Instant::now() + Duration::from_secs(60),
                clauses: 2,
                id: 8,
                question: Some("现在播到哪里了？".into()),
                ready: VecDeque::new(),
                complete_text: Some("已经播完。尚未播出。".into()),
                spoken: "已经播完。".into(),
                first_sample: Some(0),
                first_audible: Some(960),
                end_sample: 4800,
            }),
            ..Default::default()
        };
        state.abandon();
        assert_eq!(state.history.len(), 1);
        assert_eq!(state.history[0].answer, "已经播完。（播报被打断）");
        assert!(state.turn.is_none());
    }
}
