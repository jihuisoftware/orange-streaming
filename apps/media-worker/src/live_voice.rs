#[cfg(target_os = "macos")]
use crate::apple_speech as orange_voice;
pub(crate) mod backup;
mod comment_watch;
mod draft;
mod history;
mod preparation;
pub use history::Typed;
pub(crate) mod guided;
mod release;
mod timing;
use crate::monitor;
use orange_dialogue::{Dialogue, Exchange, Reply};
use orange_program::materials::{
    Catalog, Picks,
    guided::{Binding, Draft},
};
use orange_program::presenter::Dictation;
use serde_json::json;
use sha2::{Digest, Sha256};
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub room_output: bool,
    pub number: u64,
    pub target: u8,
    pub connection: i64,
}
impl Selection {
    pub fn destination(self) -> String {
        let family = if self.room_output { "output" } else { "target" };
        format!("{family}-{}", self.target)
    }
    pub fn sending(self) -> bool {
        monitor::connection_is_sending(&self.destination(), self.connection)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Origin {
    Operator,
    Studio(Selection),
    Guided,
    Audience,
}
impl Origin {
    fn context(self, state: &State) -> Vec<Exchange> {
        // No stable viewer identity is sent to the renderer. Treat each
        // selection as independent, including for catalogue follow-ups.
        state.context(self).to_vec()
    }
}

#[derive(Clone, PartialEq, Eq, serde::Serialize)]
pub enum Prompt {
    // Reserved for a specific audience selection. The actual question and
    // all edits stay on the desk until the final wording is approved.
    Manual(Selection, Option<Picks>),
    Guided {
        guide: Binding,
        draft: Draft,
    },
    Say(String),
    // Only an approved line and the local command receipt cross the
    // supervisor boundary. No question or viewer identity is required.
    TeamReply {
        receipt: i64,
        text: String,
    },
    Ask {
        sources: Option<Picks>,
        model: String,
        question: String,
        origin: Origin,
    },
}
impl Prompt {
    fn permits_backup(&self, opening: bool) -> bool {
        !opening
            && matches!(
                self,
                Self::Say(_)
                    | Self::Ask {
                        origin: Origin::Operator,
                        ..
                    }
            )
    }
    fn sources(&self) -> Option<&Picks> {
        match self {
            Self::Guided { guide, .. } => Some(&guide.sources),
            Self::Manual(_, sources) | Self::Ask { sources, .. } => sources.as_ref(),
            Self::Say(_) | Self::TeamReply { .. } => None,
        }
    }
    fn validate_sources(&self, catalog: &Catalog) -> Result<(), &'static str> {
        if let Some(picks) = self.sources()
            && (!matches!(
                self,
                Self::Manual(..)
                    | Self::Guided { .. }
                    | Self::Ask {
                        origin: Origin::Studio(_),
                        ..
                    }
            ) || catalog.resolve(picks).is_none())
        {
            return Err("invalid answer sources");
        }
        Ok(())
    }
    fn fingerprint(&self) -> [u8; 32] {
        // The bounded replay cache must not keep old questions or lines.
        Sha256::digest(serde_json::to_vec(self).expect("serializable prompt")).into()
    }
    fn valid(&self) -> bool {
        match self {
            Self::Guided { guide, draft } => guide.renderer > 0 && draft.valid(),
            Self::Manual(tag, _) => tag.number > 0 && tag.target <= 16 && tag.connection > 0,
            Self::TeamReply { receipt, text } => {
                *receipt > 0 && orange_program::team::replies::valid(text)
            }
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
    guide: Option<Binding>,
    team_receipt: Option<i64>,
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
    backup: backup::Slot,
    last_selection: u64,
    watch: Option<comment_watch::Lease>,
    comment_stop: Option<comment_watch::Stop>,
    timings: timing::Timings,
    preparation: preparation::Preparation,
    turn: Option<Turn>,
    pending_stop: Option<release::Request>,
    history: Vec<Exchange>,
    memory_revision: u64,
    context_limit: Option<u8>,
    context_revision: u64,
    accepted: VecDeque<(String, u64, [u8; 32])>,
}
impl State {
    fn team_turn(&self, receipt: i64) -> Option<u64> {
        self.turn
            .as_ref()
            .filter(|v| receipt > 0 && v.team_receipt == Some(receipt))
            .map(|t| t.id)
    }
    fn remember(&mut self, question: String, answer: String) {
        if self.history.len() >= orange_program::presenter::HISTORY_LIMIT {
            self.history.remove(0);
        }
        self.history.push(Exchange { question, answer });
        self.memory_revision += 1;
    }
    fn clear_memory(&mut self, expected: u64) -> Result<(), &'static str> {
        if self.turn.is_some() || self.memory_revision != expected {
            return Err("conversation changed");
        }
        self.history.clear();
        self.preparation.reset();
        self.context_revision += 1;
        self.timings = Default::default();
        self.memory_revision += 1;
        Ok(())
    }
    fn abandon(&mut self) {
        self.preparation.invalidate();
        self.watch = None;
        self.timings.running = None;
        if let Some(turn) = self.turn.take()
            && !turn.spoken.trim().is_empty()
            && let Some(question) = turn.question
        {
            self.remember(question, format!("{}（播报被打断）", turn.spoken));
        }
    }
}

pub struct Voice {
    pub(crate) practice: crate::rehearsal::Gate,
    materials: Arc<Catalog>,
    pub catalog_digest: String,
    review_answers: bool,
    wait_limit: Duration,
    generation: Arc<AtomicU64>,
    jobs: watch::Sender<Option<(u64, Prompt, bool)>>,
    state: Arc<Mutex<State>>,
}
struct Host {
    profile: orange_program::presenter::Presenter,
    character: String,
    materials: Arc<Catalog>,
}
impl Voice {
    pub fn start(
        character: String,
        wait_limit: Duration,
        materials: orange_program::materials::Catalog,
        review_answers: bool,
        profile: orange_program::presenter::Presenter,
        model_threads: Option<usize>,
    ) -> io::Result<Self> {
        let generation = Arc::new(AtomicU64::new(0));
        let active = Arc::clone(&generation);
        let state = Arc::new(Mutex::new(State::default()));
        let pipeline = Arc::clone(&state);
        let (jobs, mut changes) = watch::channel::<Option<(u64, Prompt, bool)>>(None);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let threads = model_threads
            .or_else(orange_dialogue::local_threads)
            .filter(|&n| n != 0);
        let mut dialogue = Dialogue::configured(threads, crate::meter::model_dispatch)?;
        let materials = Arc::new(materials);
        let host = Host {
            profile,
            character,
            materials: Arc::clone(&materials),
        };
        std::thread::spawn(move || {
            while rt.block_on(changes.changed()).is_ok() {
                // Release the watch read lock before polling or submitting.
                let current = changes.borrow_and_update().clone();
                let Some((id, prompt, operator)) = current else {
                    preparation::run(&pipeline, &host, &mut dialogue, || {
                        changes.has_changed().unwrap_or(true)
                    });
                    continue;
                };
                let cancelled = || active.load(Ordering::Acquire) != id;
                let mut speech_failure = false;
                let result = prepare(
                    id,
                    prompt,
                    &host,
                    &pipeline,
                    &mut dialogue,
                    &cancelled,
                    &mut speech_failure,
                );
                dialogue.cancel();
                if let Err(error) = result {
                    let mut state = pipeline.lock().expect("live voice");
                    if operator && speech_failure && !cancelled() && state.use_backup(id) {
                        backup::announce(id, orange_program::backup_voice::Reason::Synthesis);
                    } else if state.turn.as_ref().is_some_and(|turn| turn.id == id) {
                        state.abandon();
                        monitor::report(
                            json!({"cue":{"generation":id,"state":"failed","error":error}}),
                        );
                    }
                }
            }
        });
        Ok(Self {
            practice: Default::default(),
            catalog_digest: materials.broadcast_digest(),
            materials,
            review_answers,
            wait_limit,
            generation,
            jobs,
            state,
        })
    }
    fn valid_comment(&self, tag: Selection) -> bool {
        if tag.target == 0 {
            self.practice.accepts(tag.connection)
        } else {
            tag.sending()
        }
    }
    pub fn last_selection(&self) -> u64 {
        self.state.lock().expect("live voice").last_selection
    }

    pub fn clear_memory(&self, expected: u64) -> Result<(), &'static str> {
        let mut s = self.state.lock().expect("live voice");
        s.clear_memory(expected)?;
        self.jobs.send_replace(None);
        Ok(())
    }
    pub fn submit(&self, key: String, prompt: Prompt, opening: bool) -> Result<u64, &'static str> {
        self.submit_checked(key, prompt, opening, None, None, None)
    }
    pub fn submit_checked(
        &self,
        key: String,
        prompt: Prompt,
        opening: bool,
        dictation: Option<Dictation>,
        typed: Option<Typed>,
        watch_ms: Option<u64>,
    ) -> Result<u64, &'static str> {
        if key.is_empty() || key.len() > 96 || !prompt.valid() {
            return Err("invalid cue");
        }
        prompt.validate_sources(&self.materials)?;
        let mut s = self.state.lock().expect("live voice");
        let fingerprint = prompt.fingerprint();
        if let Some((_, id, previous)) = s.accepted.iter().find(|(k, _, _)| k == &key) {
            return if previous == &fingerprint {
                Ok(*id)
            } else {
                Err("cue ID reused with different content")
            };
        }
        if let Some(t) = &typed
            && t.context_revision
                .is_some_and(|rev| rev != s.context_revision)
        {
            return Err("dialogue context changed");
        }
        if opening && self.generation.load(Ordering::Acquire) != 0 {
            return Ok(0);
        }
        let origin = match &prompt {
            Prompt::Ask { origin, .. } => *origin,
            Prompt::Manual(tag, _) => Origin::Studio(*tag),
            Prompt::Guided { .. } => Origin::Guided,
            Prompt::Say(_) | Prompt::TeamReply { .. } => Origin::Operator,
        };
        let audience = origin != Origin::Operator;
        let clock = if let Some(d) = dictation {
            let Prompt::Ask { model, .. } = &prompt else {
                return Err("invalid cue");
            };
            if s.turn.is_some()
                || s.pending_stop.is_some()
                || s.memory_revision != d.memory_revision
                || monitor::cue_generation() != d.generation
                || d.review != (self.review_answers || audience)
            {
                return Err("dictation changed");
            }
            let elapsed = Dictation::now_ms()
                .and_then(|now| d.elapsed_before_admission(now))
                .ok_or("dictation expired")?;
            Some((d, elapsed, model))
        } else {
            None
        };
        if matches!(prompt, Prompt::TeamReply { .. })
            && (s.turn.is_some() || s.pending_stop.is_some())
        {
            return Err("voice busy");
        }
        if let Prompt::Guided { guide, .. } = &prompt
            && (opening || s.pending_stop.is_some() || monitor::cue_generation() != guide.prior)
        {
            return Err("material question changed");
        }
        if audience && (s.turn.is_some() || s.pending_stop.is_some()) {
            return Err("voice busy");
        }
        let comment = if let Origin::Studio(tag) = origin {
            Some(tag)
        } else {
            None
        };
        let watch = match watch_ms {
            Some(at) if comment.is_some() && dictation.is_none() && !opening => {
                Some(comment_watch::Lease::start(at)?)
            }
            Some(_) => return Err("invalid comment watch"),
            None => None,
        };
        if let Some(tag) = comment {
            if tag.number <= s.last_selection || tag.target == 0 && !self.valid_comment(tag) {
                return Err("selection is stale or voice busy");
            }
            s.last_selection = tag.number;
        }
        if let Some(old) = &s.turn
            && old.comment.is_some()
        {
            monitor::report(json!({"cue":{"generation":old.id,"state":"cancelled"}}));
        }
        let prepared_ms = s.preparation.prior_ms(&prompt);
        s.abandon();
        // An operator may queue the next line immediately. The old
        // interruption must still cross the encoder before it can play.
        let id = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        s.timings.running = if let Some((d, elapsed, model)) = clock {
            Some(timing::Clock::start(id, model, d, elapsed))
        } else if let (Some(t), Prompt::Ask { model, .. }) = (typed, &prompt) {
            timing::Clock::text(
                id,
                model,
                self.review_answers || audience,
                t.submitted,
                Dictation::now_ms(),
            )
        } else {
            None
        };
        let window = (s.limit(), s.context(origin).len());
        if let Some(clock) = s.timings.running.as_mut() {
            clock.context = Some(window);
            clock.prepared_ms = prepared_ms;
        }
        // Until the window fills the next prompt already extends the
        // previous one. Only a rollover needs a new common prefix.
        if !opening && !self.review_answers && window.0 == window.1 {
            s.preparation.arm(id, &prompt);
        }
        if s.accepted.len() >= 128 {
            s.accepted.pop_front();
        }
        let team_question = if origin == Origin::Audience {
            key.strip_prefix("team-")
                .and_then(|key| key.parse::<i64>().ok())
                .filter(|n| *n > 0)
        } else {
            None
        };
        let guide_id = (origin == Origin::Guided).then(|| key.clone());
        s.accepted.push_back((key, id, fingerprint));
        let manual = matches!(
            prompt,
            Prompt::Manual(..)
                | Prompt::Guided {
                    draft: Draft::Manual {},
                    ..
                }
        );
        let (question, status) = match &prompt {
            Prompt::Manual(..) => (None, "awaiting_review"),
            Prompt::Guided { .. } => (
                None,
                if manual {
                    "awaiting_review"
                } else {
                    "thinking"
                },
            ),
            Prompt::Ask { question, .. } => ((!audience).then(|| question.clone()), "thinking"),
            Prompt::Say(_) | Prompt::TeamReply { .. } => (None, "synthesizing"),
        };
        let guide = if let Prompt::Guided { guide, .. } = &prompt {
            Some(guide.clone())
        } else {
            None
        };
        s.watch = watch;
        s.turn = Some(Turn {
            guide: guide.clone(),
            team_receipt: match &prompt {
                Prompt::TeamReply { receipt, .. } => Some(*receipt),
                _ => team_question,
            },
            comment,
            review_required: audience || (self.review_answers && question.is_some()),
            draft_ready: manual,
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
        let mut cue = json!({"generation":id,"state":status,"comment":comment});
        if let Some(receipt) = team_question {
            cue["team_question"] = receipt.into();
        }
        if let Prompt::TeamReply { receipt, .. } = &prompt {
            cue["team_reply"] = (*receipt).into();
        }
        if let Some(guide) = guide {
            cue["guide"] = json!(guide);
            cue["guide_id"] = json!(guide_id);
            cue["material_refs"] = json!(
                self.materials
                    .resolve(&guide.sources)
                    .expect("validated launch catalogue")
                    .iter()
                    .map(|card| &card.code)
                    .collect::<Vec<_>>()
            );
        }
        if let Some(picks) = prompt.sources() {
            cue["picked_slots"] = json!(picks.slots);
        }
        if manual {
            cue["manual"] = true.into();
            cue["draft"] = "".into();
        }
        monitor::report(json!({"cue":cue}));
        let operator = prompt.permits_backup(opening);
        self.jobs.send_replace(Some((id, prompt, operator)));
        Ok(id)
    }
    pub fn review(
        &self,
        id: u64,
        approved: Option<String>,
        guide: Option<&Binding>,
    ) -> Result<(), &'static str> {
        let mut s = self.state.lock().expect("live voice");
        if approved.is_some() && s.watch.is_some_and(|w| w.expired()) {
            return Err("comment watch expired");
        }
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
            if t.guide.as_ref() != guide {
                return Err("material question changed");
            }
            if t.comment.is_some_and(|tag| !self.valid_comment(tag)) {
                return Err("comment destination changed");
            }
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
            s.timings.approved(id);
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
    pub fn review_remaining_ms(&self, id: u64) -> Option<u64> {
        let state = self.state.lock().expect("live voice");
        let t = state
            .turn
            .as_ref()
            .filter(|t| t.id == id && t.review_required && t.draft_ready && t.approved.is_none())?;
        Some(
            t.deadline
                .saturating_duration_since(std::time::Instant::now())
                .as_millis() as u64,
        )
    }
    pub fn waiting_for_approval(&self, id: u64) -> bool {
        self.state
            .lock()
            .expect("live voice")
            .turn
            .as_ref()
            .is_some_and(|t| t.id == id && t.review_required && t.approved.is_none())
    }
    /// A late withdrawal cannot stop a subsequent turn, a script or an
    /// unrelated operator announcement. Match and cancel under one lock.
    pub fn withdraw_team(&self, receipt: i64) {
        let mut state = self.state.lock().expect("live voice");
        let Some(turn) = state.team_turn(receipt) else {
            return;
        };
        self.cancel_locked(&mut state, true);
        if let Some(pending) = &mut state.pending_stop {
            pending.tag_team(receipt, turn);
        }
    }

    pub fn withdraw(&self, number: u64) {
        let mut s = self.state.lock().expect("live voice");
        if s.turn
            .as_ref()
            .and_then(|t| t.comment)
            .is_some_and(|c| c.number == number)
        {
            self.cancel_locked(&mut s, false);
            s.comment_reason("withdrawn");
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
        Some(self.cancel_locked(&mut s, true))
    }
    pub fn interrupt(&self) -> u64 {
        self.cancel_locked(&mut self.state.lock().expect("live voice"), true)
    }
    pub fn cancel(&self) -> u64 {
        self.cancel_locked(&mut self.state.lock().expect("live voice"), false)
    }
    fn cancel_locked(&self, s: &mut State, smooth: bool) -> u64 {
        if s.turn.is_none()
            && let Some(pending) = s.pending_stop.as_mut()
            && pending.id() == self.generation.load(Ordering::Acquire)
        {
            // Repeated stops must not restart the latency clock or overwrite
            // a team withdrawal. A hard takeover always wins over a ramp.
            pending.strengthen(smooth);
            return pending.id();
        }
        if let Some(old) = &s.turn
            && old.comment.is_some()
        {
            monitor::report(json!({"cue":{"generation":old.id,"state":"cancelled"}}));
        }
        if let Some(turn) = &s.turn
            && let Some(tag) = turn.comment
        {
            s.comment_stop = Some(comment_watch::Stop::new(tag, turn.id));
        }
        let id = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        s.abandon();
        s.pending_stop = Some(match s.pending_stop.take() {
            Some(prior) => prior.superseded(id, smooth),
            None => release::Request::new(id, smooth),
        });
        self.jobs.send_replace(None);
        monitor::report(json!({"cue":{"generation":id,"state":"cancelled","silenced":false}}));
        id
    }
}

/// Shorten only the initial digital silence of a generated answer. Keep
/// 20 ms before the first nonzero sample and never cut a word or a pause.
fn remove_lead_in(pcm: &mut Vec<i16>) -> usize {
    let Some(first) = pcm.iter().position(|&v| v != 0) else {
        return 0;
    };
    let removed = first.saturating_sub(960).min(9600);
    if removed > 0 {
        pcm.drain(..removed);
    }
    removed
}

fn approved_text(id: u64, state: &Mutex<State>, cancelled: &impl Fn() -> bool) -> Option<String> {
    loop {
        if cancelled() {
            return None;
        }
        {
            let live = state.lock().expect("live voice");
            let turn = live.turn.as_ref().filter(|t| t.id == id)?;
            if let Some(text) = &turn.approved {
                return Some(text.clone());
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn prepare(
    id: u64,
    prompt: Prompt,
    host: &Host,
    state: &Mutex<State>,
    dialogue: &mut Dialogue,
    cancelled: &impl Fn() -> bool,
    speech_failure: &mut bool,
) -> Result<(), String> {
    if cancelled() {
        return Ok(());
    }
    let generated = matches!(
        &prompt,
        Prompt::Ask { .. }
            | Prompt::Guided {
                draft: Draft::Model { .. },
                ..
            }
    );
    let mut first = true;
    let mut synthesize = |text: String| -> Result<(), String> {
        if cancelled() {
            return Ok(());
        }
        let initial = first;
        if initial {
            state.lock().expect("live voice").timings.clause(id);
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
        let mut pcm = match orange_voice::programme_pcm_with(&text, &host.profile.voice, cancelled)
        {
            Ok(Some(v)) if !v.is_empty() => v,
            Ok(None) => return Ok(()),
            result => {
                *speech_failure = true;
                return Err(result
                    .err()
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| "合成音频为空".into()));
            }
        };
        let removed = if initial && generated {
            remove_lead_in(&mut pcm)
        } else {
            0
        };
        let mut active = state.lock().expect("live voice");
        if initial {
            active.timings.ready(id, removed);
        }
        if let Some(t) = active.turn.as_mut().filter(|t| t.id == id) {
            t.ready.push_back(Clip { text, pcm });
        }
        Ok(())
    };
    let full = match prompt {
        Prompt::Manual(..)
        | Prompt::Guided {
            draft: Draft::Manual {},
            ..
        } => {
            let Some(text) = approved_text(id, state, cancelled) else {
                return Ok(());
            };
            synthesize(text.clone())?;
            text
        }
        Prompt::Guided {
            guide,
            draft: Draft::Model { model, question },
        } => {
            let presenter = orange_dialogue::Host {
                name: &host.character,
                profile: &host.profile,
            };
            dialogue
                .ask_selected(
                    &model,
                    presenter,
                    &question,
                    &host.materials,
                    &guide.sources,
                )
                .ok_or("invalid answer sources")?;
            let Some(text) = draft::wait(id, None, state, dialogue, cancelled)? else {
                return Ok(());
            };
            synthesize(text.clone())?;
            text
        }
        Prompt::Say(text) | Prompt::TeamReply { text, .. } => {
            synthesize(text.clone())?;
            text
        }
        Prompt::Ask {
            sources,
            model,
            question,
            origin,
        } => {
            let (review, history) = {
                let s = state.lock().expect("live voice");
                let Some(turn) = s.turn.as_ref().filter(|turn| turn.id == id) else {
                    return Ok(());
                };
                (turn.review_required, origin.context(&s))
            };
            let presenter = orange_dialogue::Host {
                name: &host.character,
                profile: &host.profile,
            };
            let references = if let Some(picks) = sources {
                dialogue
                    .ask_selected(&model, presenter, &question, &host.materials, &picks)
                    .ok_or("invalid answer sources")?
            } else {
                dialogue.ask_presenter(
                    &model,
                    presenter,
                    &history,
                    &question,
                    &host.materials,
                    !review,
                )
            };
            let local = matches!(origin, Origin::Studio(_));
            monitor::report(
                json!({"cue":{"generation":id,"material_refs":references,"draft_control":local}}),
            );
            if let Origin::Studio(tag) = origin {
                let Some(text) = draft::wait(id, Some(tag), state, dialogue, cancelled)? else {
                    return Ok(());
                };
                synthesize(text.clone())?;
                text
            } else {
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
                                s.timings.draft(id);
                                monitor::report(
                                    json!({"cue":{"generation":id,"state":"awaiting_review","draft":full}}),
                                );
                            }
                            let Some(reviewed) = approved_text(id, state, cancelled) else {
                                return Ok(());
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
    previous: Option<i16>,
    silence: Option<release::Boundary>,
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
        // A reconnected destination must not inherit a previous viewer's
        // pending or audible answer, even with the desk disconnected.
        if s.turn
            .as_ref()
            .and_then(|t| t.comment)
            .is_some_and(|tag| !voice.valid_comment(tag))
        {
            voice.cancel_locked(&mut s, false);
            s.comment_reason("connection");
        } else if s.watch.is_some_and(|watch| watch.expired()) {
            voice.cancel_locked(&mut s, false);
            s.comment_reason("expired");
        }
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
        if let Some(request) = s.pending_stop {
            let previous = self.previous;
            *self = Self::default();
            self.silence = Some(request.boundary(sample, previous));
            // Reserve the role for any newly queued line without consuming
            // that line or advancing the paused script.
            return (block, 0, s.turn.as_ref().map(|turn| turn.id));
        }
        let Some(turn) = &mut s.turn else {
            *self = Self::default();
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
            if captions && !clip.text.is_empty() && (visual_count == 0 || n >= N / 2) {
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
    pub fn release(&mut self, pcm: &mut [i16]) {
        if let Some(boundary) = &mut self.silence {
            boundary.apply(pcm);
        }
    }
    pub fn encoded(&mut self, voice: &Voice, delivered: bool, audible: bool, pcm: &[i16]) {
        let audible = delivered && audible;
        self.previous = if self.silence.is_none() && audible && pcm.iter().any(|&v| v != 0) {
            pcm.last().copied()
        } else {
            None
        };
        let mut s = voice.state.lock().expect("live voice");
        if let Some(boundary) = self.silence.take()
            && let Some(event) = boundary.commit(&mut s.pending_stop, delivered, audible)
        {
            if let Some(stop) = &mut s.comment_stop {
                stop.confirm(&event["programme_silence"]);
            }
            monitor::report(event);
        }
        if let Some(sample) = self.onset
            && audible
            && s.turn.as_ref().is_some_and(|t| t.id == self.id)
        {
            s.timings.audible(self.id, sample);
        }
        if s.turn.is_none()
            && s.pending_stop.is_none()
            && s.preparation.advance(std::time::Instant::now(), audible)
        {
            voice.jobs.send_replace(None);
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
        s.watch = None;
        let text = turn.complete_text.unwrap();
        let start = turn.first_sample.unwrap_or(turn.end_sample);
        if let Some(question) = turn.question {
            s.remember(question, text.clone());
            let now = std::time::Instant::now();
            if turn.first_audible.is_some()
                && s.preparation.queue(turn.id, now)
                && s.preparation.advance(now, audible)
            {
                voice.jobs.send_replace(None);
            }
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
    #[ignore = "run separately with the process-wide worker monitor and generated PCM"]
    fn queued_operator_line_and_team_takeover_preserve_the_stop_boundary() {
        monitor::init(std::iter::empty(), None, None, true);
        let (jobs, _rx) = watch::channel(None);
        let voice = Voice {
            practice: Default::default(),
            materials: Arc::default(),
            catalog_digest: String::new(),
            review_answers: false,
            wait_limit: Duration::from_secs(30),
            generation: Arc::new(AtomicU64::new(0)),
            state: Arc::default(),
            jobs,
        };
        let speak = |key: &str, level: i16| {
            let id = voice
                .submit(key.into(), Prompt::Say("test".into()), false)
                .unwrap();
            let mut state = voice.state.lock().unwrap();
            let turn = state.turn.as_mut().unwrap();
            turn.ready.push_back(Clip {
                text: "test".into(),
                pcm: vec![level; 1920],
            });
            turn.complete_text = Some("test".into());
            id
        };
        let mut track = Track::default();
        let initial = speak("first", 3400);
        let (pcm, _, _) = track.block::<1600>(&voice, 0, true, 0);
        assert_eq!(pcm, [3400; 1600]);
        track.encoded(&voice, true, true, &pcm);
        let stop = voice.interrupt();
        assert!(stop > initial);
        assert_eq!(voice.interrupt(), stop);
        let next = speak("second", 6400);
        assert!(next > stop);
        let (mut block, mouth, reserved) = track.block::<1600>(&voice, 1600, true, 0);
        assert_eq!((mouth, reserved), (0, Some(next)));
        assert!(track.caption.is_none());
        track.release(&mut block);
        assert_eq!(block[0], 3400);
        assert!(block[144..].iter().all(|&v| v == 0));
        track.encoded(&voice, false, true, &block);
        assert!(monitor::snapshot(false, None)["interruptions"].is_null());
        let (mut retry, _, _) = track.block::<1600>(&voice, 3200, true, 0);
        track.release(&mut retry);
        assert_eq!(retry, [0; 1600]);
        track.encoded(&voice, true, true, &retry);
        let snapshot = monitor::snapshot(false, None);
        assert_eq!(snapshot["interruptions"]["generation"], stop);
        assert_eq!(snapshot["interruptions"]["audible"], 1);
        assert_eq!(snapshot["cue"]["generation"], next);
        assert!(snapshot["cue"]["silenced"].is_null());
        let (line, _, _) = track.block::<1920>(&voice, 4800, true, 0);
        assert_eq!(line, [6400; 1920]);
        track.encoded(&voice, true, true, &line);
        let team = voice
            .submit(
                "team-17".into(),
                Prompt::TeamReply {
                    receipt: 17,
                    text: "已审核".into(),
                },
                false,
            )
            .unwrap();
        voice.withdraw_team(17);
        let cancelled = voice.cancel();
        assert_eq!(voice.interrupt(), cancelled);
        assert!(monitor::team_answers().1.is_empty());
        let (mut covered, _, _) = track.block::<1920>(&voice, 6720, true, 0);
        track.release(&mut covered);
        assert_eq!(covered, [0; 1920]);
        track.encoded(&voice, true, false, &covered);
        let (_, stops) = monitor::team_answers();
        assert_eq!(stops.len(), 1);
        assert_eq!(
            (stops[0].turn, stops[0].receipt, stops[0].sample_48k),
            (team, 17, 6720)
        );
        assert_eq!(
            monitor::snapshot(false, None)["interruptions"]["audible"],
            1
        );
    }

    #[test]
    fn trimming_keeps_quiet_consonants_and_deliberate_gaps() {
        let mut audio = vec![0; 4800];
        audio.extend([1, 0, -1, 0, 0, 0, 10000]);
        assert_eq!(remove_lead_in(&mut audio), 3840);
        assert_eq!(&audio[960..], &[1, 0, -1, 0, 0, 0, 10000]);
        assert_eq!(remove_lead_in(&mut audio), 0);
        assert_eq!(remove_lead_in(&mut vec![0; 5000]), 0);
        let mut gap = vec![0; 20000];
        gap.push(-100);
        assert_eq!(remove_lead_in(&mut gap), 9600);
    }
    #[test]
    fn selections_never_inherit_operator_context_even_for_catalogue_followups() {
        let mut s = State::default();
        for i in 0..8 {
            s.remember(format!("提问{i}"), format!("回答{i}"));
        }
        assert_eq!(s.history.len(), 6);
        assert_eq!(Origin::Operator.context(&s)[0].question, "提问2");
        let selection = Origin::Studio(Selection {
            room_output: false,
            number: 1,
            target: 1,
            connection: 4,
        });
        let question = |origin| Prompt::Ask {
            sources: None,
            origin,
            model: "local".into(),
            question: "它呢？".into(),
        };
        for origin in [Origin::Audience, selection] {
            assert!(origin.context(&s).is_empty());
            assert_ne!(
                question(origin).fingerprint(),
                question(Origin::Operator).fingerprint()
            );
        }
        assert_ne!(
            question(selection).fingerprint(),
            question(Origin::Audience).fingerprint()
        );
        assert!(s.clear_memory(7).is_err());
        assert_eq!(s.history.len(), 6);
        s.clear_memory(8).unwrap();
        assert!(s.history.is_empty());
        assert!(s.clear_memory(8).is_err());
        assert_eq!(s.memory_revision, 9);
    }
    #[test]
    fn source_bound_questions_require_a_studio_selection_and_distinct_replay_keys() {
        use orange_program::materials::Card;
        let mut cat = Catalog {
            cards: vec![Card {
                code: "c".into(),
                title: "Cup".into(),
                facts: "Blue".into(),
                approved: true,
                ..Default::default()
            }],
        };
        let picks = cat.pick(&[0]).unwrap();
        let tag = Selection {
            room_output: false,
            number: 2,
            target: 1,
            connection: 5,
        };
        let ask = |origin, sources| Prompt::Ask {
            model: "local".into(),
            question: "颜色？".into(),
            origin,
            sources,
        };
        let chosen = ask(Origin::Studio(tag), Some(picks.clone()));
        assert!(chosen.validate_sources(&cat).is_ok());
        assert_ne!(
            chosen.fingerprint(),
            ask(Origin::Studio(tag), None).fingerprint()
        );
        for origin in [Origin::Operator, Origin::Audience] {
            assert!(
                ask(origin, Some(picks.clone()))
                    .validate_sources(&cat)
                    .is_err()
            );
        }
        cat.cards[0].facts = "Red".into();
        assert!(chosen.validate_sources(&cat).is_err());
        assert!(
            Prompt::Manual(tag, Some(picks))
                .validate_sources(&cat)
                .is_err()
        );
    }

    #[test]
    fn interrupted_history_only_contains_clauses_that_reached_the_encoder() {
        let mut state = State {
            turn: Some(Turn {
                guide: None,
                team_receipt: None,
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
        assert!(state.clear_memory(0).is_err());
        assert_eq!(state.team_turn(8), None);
        state.turn.as_mut().unwrap().team_receipt = Some(23);
        assert_eq!(state.team_turn(8), None);
        assert_eq!(state.team_turn(22), None);
        assert_eq!(state.team_turn(23), Some(8));
        state.abandon();
        assert_eq!(state.history.len(), 1);
        assert_eq!(state.history[0].answer, "已经播完。（播报被打断）");
        assert!(state.turn.is_none());
    }
}
